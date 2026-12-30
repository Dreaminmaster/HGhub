//! iOS-only app-local transport. Does not spawn a process or install a VPN.
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::Manager;

#[link(name = "hghubwarp", kind = "static")]
extern "C" {
    fn hghub_warp_registered(path: *const c_char) -> c_int;
    fn hghub_warp_register(path: *const c_char, accept: c_int) -> c_int;
    fn hghub_warp_start(path: *const c_char, h2: c_int, port: *mut u16, token: *mut c_char, token_len: c_int) -> c_int;
    fn hghub_warp_running() -> c_int;
    fn hghub_warp_stop();
}

#[derive(Clone)]
struct Running { port: u16, token: String, transport: &'static str }
static RUNNING: Lazy<Mutex<Option<Running>>> = Lazy::new(|| Mutex::new(None));
static START: Lazy<tokio::sync::Mutex<()>> = Lazy::new(|| tokio::sync::Mutex::new(()));

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|_| "应用数据目录不可用")?.join("warp-ios");
    std::fs::create_dir_all(&dir).map_err(|_| "无法创建 WARP 数据目录")?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|_| "无法保护 WARP 数据目录")?;
    Ok(dir.join("config.json"))
}
fn cpath(app: &tauri::AppHandle) -> Result<CString, String> {
    CString::new(config_path(app)?.as_os_str().as_encoded_bytes()).map_err(|_| "无效的 WARP 数据目录".into())
}
pub fn proxy_url() -> Option<String> {
    let state = RUNNING.lock().ok()?;
    let active = state.as_ref()?;
    if unsafe { hghub_warp_running() } != 1 { return None; }
    Some(format!("http://127.0.0.1:{}", active.port))
}
pub fn auth(proxy: reqwest::Proxy) -> Result<reqwest::Proxy, String> {
    let state = RUNNING.lock().map_err(|_| "WARP 状态不可用")?;
    let active = state.as_ref().ok_or("WARP 未连接")?;
    Ok(proxy.basic_auth("hghub", &active.token))
}
pub fn shutdown() {
    if let Ok(mut state) = RUNNING.lock() {
        *state = None;
        unsafe { hghub_warp_stop(); }
    }
    crate::net::refresh_client();
}
pub fn status(app: &tauri::AppHandle) -> Value {
    let registered = cpath(app).ok().is_some_and(|p| unsafe { hghub_warp_registered(p.as_ptr()) == 1 });
    let running = proxy_url().is_some();
    let transport = RUNNING.lock().ok().and_then(|s| s.as_ref().map(|v| v.transport));
    json!({"available":true, "registered":registered, "running":running,
        "active":running && crate::net::proxy_state()["mode"] == "warp",
        "transport":transport, "mode":crate::net::proxy_state()["mode"]})
}

fn start(path: CString, h2: bool) -> Result<Running,String> {
    let mut port=0u16;
    let mut token=[0 as c_char;65];
    let code=unsafe { hghub_warp_start(path.as_ptr(),h2 as c_int,&mut port,token.as_mut_ptr(),token.len() as c_int) };
    if code!=0 || port==0 {
        unsafe { hghub_warp_stop(); }
        return Err(format!("iOS 内置网络启动失败（代码 {code}）"));
    }
    let secret=unsafe { CStr::from_ptr(token.as_ptr()) }.to_str().unwrap_or("").to_owned();
    if secret.len()!=64 || !secret.bytes().all(|b| b.is_ascii_hexdigit()) {
        unsafe { hghub_warp_stop(); }
        return Err("内置网络认证初始化失败".into());
    }
    Ok(Running{port,token:secret,transport:if h2{"HTTP/2-TCP"}else{"MASQUE-QUIC"}})
}

async fn verify(active: &Running) -> Result<Value, String> {
    let p=reqwest::Proxy::all(format!("http://127.0.0.1:{}",active.port))
        .map_err(|_|"本地代理地址错误")?.basic_auth("hghub",&active.token);
    let c=reqwest::Client::builder().no_proxy().proxy(p).connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(22)).redirect(reqwest::redirect::Policy::none())
        .build().map_err(|_|"无法创建连接检测")?;
    let r=c.get("https://www.cloudflare.com/cdn-cgi/trace").send().await.map_err(|_|"无法验证 WARP 出口")?;
    if !r.status().is_success(){return Err("WARP 出口检测失败".into());}
    let body=r.text().await.map_err(|_|"WARP 检测格式错误")?;
    if !body.lines().any(|l| matches!(l.trim(), "warp=on" | "warp=plus")) {
        return Err("尚未验证到 WARP 出口".into());
    }
    let colo = body.lines().find_map(|l| l.strip_prefix("colo="))
        .filter(|v| v.len() == 3 && v.bytes().all(|b| b.is_ascii_uppercase()));
    let http = body.lines().find_map(|l| l.strip_prefix("http="))
        .filter(|v| matches!(*v, "http/1.1" | "http/2" | "http/3"));
    Ok(json!({"ok":true,"transport":active.transport,"colo":colo,"http":http}))
}

pub async fn check_egress() -> Value {
    let active=RUNNING.lock().ok().and_then(|s|s.clone());
    match active {
        Some(a) => verify(&a).await.unwrap_or_else(|_| json!({"ok":false,"transport":a.transport,"error_kind":"egress_not_verified"})),
        None => json!({"ok":false,"error_kind":"not_connected"}),
    }
}

pub async fn enable(app: tauri::AppHandle, accept_terms: bool) -> Result<Value,String>{
    let _guard=START.lock().await;
    if proxy_url().is_some() {
        if check_egress().await["ok"] == true {
            crate::net::proxy_set("warp","")?;
            return Ok(status(&app));
        }
        let _=tokio::task::spawn_blocking(shutdown).await;
    }
    let path=cpath(&app)?;
    let reg_path=path.clone();
    let registered=tokio::task::spawn_blocking(move||unsafe{hghub_warp_registered(reg_path.as_ptr())==1}).await.map_err(|_|"注册状态检查失败")?;
    if !registered{
        if !accept_terms{return Err("首次使用须确认 Cloudflare WARP 服务条款".into());}
        let reg=path.clone();
        let code=tokio::task::spawn_blocking(move||unsafe{hghub_warp_register(reg.as_ptr(),1)}).await.map_err(|_|"注册任务失败")?;
        if code!=0 {return Err(format!("WARP 注册失败（代码 {code}）。请勿反复重试；未覆盖旧凭据。"));}
    }
    let _=tokio::task::spawn_blocking(shutdown).await;
    let mut err="内置 WARP 未连接".to_owned();
    for h2 in [false,true] {
        let p=path.clone();
        match tokio::task::spawn_blocking(move||start(p,h2)).await.map_err(|_|"网络核心启动任务失败")? {
            Ok(active)=>match verify(&active).await{
                Ok(_)=>{
                    *RUNNING.lock().map_err(|_|"WARP 状态锁失败")?=Some(active);
                    if let Err(e)=crate::net::proxy_set("warp",""){let _=tokio::task::spawn_blocking(shutdown).await;return Err(e);}
                    return Ok(status(&app));
                }
                Err(e)=>{err=e;let _=tokio::task::spawn_blocking(shutdown).await;}
            },
            Err(e)=>{err=e;}
        }
    }
    Err(format!("QUIC 和 HTTP/2 均未验证出口：{err}"))
}
pub async fn disable(app: tauri::AppHandle) -> Result<Value,String>{
    let _guard=START.lock().await;
    crate::net::proxy_set("system","")?;
    let _=tokio::task::spawn_blocking(shutdown).await;
    Ok(status(&app))
}
