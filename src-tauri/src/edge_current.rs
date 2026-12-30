//! iOS adapter for the site's publicly advertised encrypted API protocol.
//! Protocol interoperability based on Czerror/HGhub's MIT-licensed edge.rs,
//! revision 3a4c27f6eafd6ea066cc9fdbc6ec0e26eb520404.
//! See native/edge-notices/HGhub-upstream-MIT.txt. No retired endpoint fallback,
//! unknown origins, authorization bypass, raw response logging or replay.
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64U};
use base64::Engine as _;
use hkdf::Hkdf;
use once_cell::sync::Lazy;
use p256::ecdh::EphemeralSecret;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::PublicKey;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PROTOCOL: &str = "dx150-edge-v1";
const MAX_SEQ: u32 = 16384;
const MAX_HTML: usize = 4 * 1024 * 1024;
const MAX_REPLY: usize = 16 * 1024 * 1024;
const SCOPES: [&str; 4] = ["user", "playback", "dynamic", "public"];
const ORIGINS: [&str; 2] = ["https://huangguoai.com", "https://huangguoai.ai"];

struct Session {
    info: String, kid: String, sid: String, seq: u32,
    offset: i64, expires: i64, req: Aes256Gcm, res: Aes256Gcm,
}
type Slot = tokio::sync::Mutex<Option<Session>>;
static SESSIONS: Lazy<HashMap<(&'static str,&'static str),Slot>> = Lazy::new(|| {
    ORIGINS.into_iter().flat_map(|o|SCOPES.into_iter().map(move |s|((o,s),Slot::new(None)))).collect()
});
type RoutesCache = HashMap<&'static str,tokio::sync::Mutex<Option<(Instant,Value)>>>;
static ROUTES: Lazy<RoutesCache> = Lazy::new(||ORIGINS.into_iter().map(|o|(o,tokio::sync::Mutex::new(None))).collect());

fn now()->i64 {SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_secs() as i64).unwrap_or(0)}
fn b64u(bytes:&[u8])->String {B64U.encode(bytes)}
fn unb64_url(s:&str)->Result<Vec<u8>,String>{B64U.decode(s.trim_end_matches('=')).map_err(|_|"加密响应编码无效".into())}
fn unb64_std(s:&str)->Result<Vec<u8>,String>{
    B64.decode(s).or_else(|_|base64::engine::general_purpose::STANDARD_NO_PAD.decode(s.trim_end_matches('='))).map_err(|_|"响应编码无效".into())
}
fn trusted_origin(origin:&str)->Result<&'static str,String> {
    ORIGINS.into_iter().find(|o|*o==origin).ok_or_else(||"此线路未确认支持新版加密接口".into())
}

async fn read_bounded(mut resp:reqwest::Response, limit:usize)->Result<Vec<u8>,String>{
    if resp.content_length().is_some_and(|n|n>limit as u64){return Err("上游响应超出安全限制".into());}
    let mut data=Vec::new();
    while let Some(chunk)=resp.chunk().await.map_err(|_|"网络响应读取失败")? {
        if chunk.len()>limit.saturating_sub(data.len()){return Err("上游响应超出安全限制".into());}
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}
fn bounded_error(status:u16,text:&str)->String {
    // Preserve only the provider's known inactive-interface indication, never arbitrary body strings.
    let inactive=serde_json::from_str::<Value>(text).ok().is_some_and(|v|v.get("msg").and_then(Value::as_str)==Some("接口已停用"));
    if inactive{format!("HTTP {status}: 接口已停用")}else{format!("HTTP {status}")}
}
fn parse_response(status:u16,text:&str)->Result<Value,String>{
    if !(200..300).contains(&status){return Err(bounded_error(status,text));}
    serde_json::from_str(text).map_err(|_|"内容接口返回无效 JSON".into())
}

// Same-origin HTTPS with the user's existing app-local networking mode. No redirects:
// neither a route-table response nor a handshake may expand credential trust.
async fn post_json(origin:&'static str,scope:&'static str,body:&Value,stage:&str,meta:&Mutex<Value>)->Result<Value,String>{
    if !SCOPES.contains(&scope){return Err("未允许的加密路由".into());}
    let endpoint=format!("{origin}/api/{scope}/request");
    let (target,client)=crate::net::client_for(&endpoint).await?;
    if target.origin().ascii_serialization()!=origin{return Err("跨域加密请求已拒绝".into());}
    let resp=client.post(target)
        .header("Accept","application/json")
        .header("Referer",format!("{origin}/"))
        .json(body)
        .send().await.map_err(|e|crate::net::err_text(&e))?;
    let status=resp.status().as_u16();
    let mut diagnostic=crate::net::diagnostic_response(resp.headers(),status);
    diagnostic["stage"]=json!(stage);
    if let Ok(mut v)=meta.lock(){*v=diagnostic;}
    if !(200..300).contains(&status) && status!=503{return Err(format!("HTTP {status}"));}
    let bytes=read_bounded(resp,if status==503{8192}else{MAX_REPLY}).await?;
    let text=std::str::from_utf8(&bytes).map_err(|_|"加密响应格式无效")?;
    parse_response(status,text)
}

fn parse_routes(html:&str)->Option<Value> {
    let marker=html.find("\"encryptedAPIRoutes\"")?;
    let colon=html[marker..].find(':')?+marker;
    let mut de=serde_json::Deserializer::from_str(html.get(colon+1..)?.trim_start());
    let value=Value::deserialize(&mut de).ok()?;
    let obj=value.as_object()?;
    if obj.is_empty() || obj.len()>16{return None;}
    if !SCOPES.iter().any(|s|obj.get(*s).is_some_and(|v|v.is_array())){return None;}
    Some(value)
}
fn matches_route(pattern:&str,method:&str,path:&str)->bool {
    let Some((pm,pp))=pattern.split_once(' ') else{return false;};
    if pm!=method{return false;}
    let ps:Vec<_>=pp.split('/').collect();
    let segs:Vec<_>=path.split('?').next().unwrap_or(path).split('/').collect();
    ps.len()==segs.len() && ps.iter().zip(segs.iter()).all(|(p,s)|p==s || (p.starts_with(':') && !s.is_empty()))
}
fn choose_scope(table:&Value,method:&str,path:&str)->Option<&'static str>{
    if !path.starts_with("/api/") || path.contains('#') || path.contains('\\') || path.chars().any(char::is_control){return None;}
    SCOPES.into_iter().find(|scope|table.get(*scope).and_then(Value::as_array).is_some_and(|rows|
        rows.iter().filter_map(Value::as_str).any(|r|matches_route(r,method,path))))
}
async fn routes(origin:&'static str,meta:&Mutex<Value>)->Result<Value,String>{
    let mut slot=ROUTES.get(origin).ok_or("未验证的线路")?.lock().await;
    if let Some((at,v))=slot.as_ref(){if at.elapsed()<Duration::from_secs(300){return Ok(v.clone());}}

    let (target,client)=crate::net::client_for(&format!("{origin}/")).await?;
    if target.origin().ascii_serialization()!=origin{return Err("跨域路由读取已拒绝".into());}
    let resp=client.get(target).send().await.map_err(|e|crate::net::err_text(&e))?;
    let status=resp.status().as_u16();
    let mut report=crate::net::diagnostic_response(resp.headers(),status);
    report["stage"]=json!("route_discovery");
    if let Ok(mut v)=meta.lock(){*v=report;}
    if !(200..300).contains(&status){return Err(format!("HTTP {status}"));}
    let bytes=read_bounded(resp,MAX_HTML).await?;
    let html=std::str::from_utf8(&bytes).map_err(|_|"站点路由配置格式无效")?;
    let table=parse_routes(html).ok_or("站点未发布新版 API 路由")?;
    *slot=Some((Instant::now(),table.clone()));
    Ok(table)
}
fn string_field(v:&Value,key:&str)->Result<String,String>{
    v.get(key).and_then(Value::as_str).filter(|s|!s.is_empty() && s.len()<=256 && !s.chars().any(char::is_control))
        .map(str::to_owned).ok_or_else(||"加密握手响应无效".into())
}
async fn open(origin:&'static str,scope:&'static str,meta:&Mutex<Value>)->Result<Session,String>{
    let secret=EphemeralSecret::random(&mut rand::rngs::OsRng);
    let client_pub=secret.public_key().to_encoded_point(false);
    let hello=post_json(origin,scope,&json!({"v":1,"type":"hello","client_pub":b64u(client_pub.as_bytes())}),"hello",meta).await?;
    let kid=string_field(&hello,"kid")?;
    let sid=string_field(&hello,"sid")?;
    let site=string_field(&hello,"site")?;
    let server_time=hello.get("server_time").and_then(Value::as_i64).ok_or("加密握手响应无效")?;
    let expires_at=hello.get("expires_at").and_then(Value::as_i64).ok_or("加密握手响应无效")?;
    let local=now();
    let offset=server_time.checked_sub(local).ok_or("服务端时间无效")?;
    let age=expires_at.checked_sub(server_time).ok_or("会话到期时间无效")?;
    if offset.unsigned_abs()>600 || age<=5 || age>86400{return Err("加密会话时间无效".into());}
    let server_pub=unb64_url(&string_field(&hello,"server_pub")?)?;
    let salt=unb64_url(&string_field(&hello,"salt")?)?;
    if salt.len()!=32{return Err("加密握手 salt 无效".into());}
    let peer=PublicKey::from_sec1_bytes(&server_pub).map_err(|_|"加密公钥无效")?;
    let shared=secret.diffie_hellman(&peer);
    let hk=Hkdf::<Sha256>::new(Some(&salt),shared.raw_secret_bytes().as_slice());
    let info=format!("{PROTOCOL}\n{scope}\n{site}\n{kid}\n{sid}");
    let mut req_key=[0u8;32];let mut res_key=[0u8;32];
    hk.expand(format!("{info}\nreq").as_bytes(),&mut req_key).map_err(|_|"密钥派生失败")?;
    hk.expand(format!("{info}\nres").as_bytes(),&mut res_key).map_err(|_|"密钥派生失败")?;
    Ok(Session{info,kid,sid,seq:0,offset,expires:local+age.min(3600),
        req:Aes256Gcm::new_from_slice(&req_key).map_err(|_|"密钥派生失败")?,
        res:Aes256Gcm::new_from_slice(&res_key).map_err(|_|"密钥派生失败")?})
}
fn nonce(seq:u32)->[u8;12]{let mut iv=[0u8;12];iv[8..].copy_from_slice(&seq.to_be_bytes());iv}

pub async fn call(origin:&str,method:&str,path:&str,body:Option<&Value>,token:Option<&str>,meta:&Mutex<Value>)->Result<Value,String>{
    let origin=trusted_origin(origin)?;
    let table=routes(origin,meta).await?;
    let scope=choose_scope(&table,method,path).ok_or("站点未公布此操作的加密 API 路由")?;
    // Hold one session per origin/scope; taking the slot means timeouts and any malformed
    // responses discard keys and sequence so a nonce can never be reused after failure.
    let mut slot=SESSIONS.get(&(origin,scope)).ok_or("未允许的加密路由")?.lock().await;
    let mut s=match slot.take(){Some(s) if s.expires>now()+5 && s.seq<MAX_SEQ=>s,_=>open(origin,scope,meta).await?};
    let seq=s.seq+1;
    let ts=now()+s.offset;
    let iv=nonce(seq);
    let aad=|dir:&str|format!("{}\n{dir}\n{seq}\n{ts}",s.info).into_bytes();
    let encoded=match body {Some(v)=>B64.encode(serde_json::to_vec(v).map_err(|_|"请求编码失败")?),None=>String::new()};
    let mut packet=json!({"request":{"method":method,"path":path,"body":encoded,"content_type":if body.is_some(){"application/json"}else{""}}});
    if let Some(t)=token.filter(|t|!t.is_empty()){packet["authorization"]=json!(format!("Bearer {t}"));}
    let plain=serde_json::to_vec(&packet).map_err(|_|"请求编码失败")?;
    let encrypted=s.req.encrypt(Nonce::from_slice(&iv),Payload{msg:&plain,aad:&aad("req")}).map_err(|_|"加密请求失败")?;
    let outer=post_json(origin,scope,&json!({"v":1,"type":"call","kid":s.kid,"sid":s.sid,"seq":seq,"ts":ts,"ciphertext":b64u(&encrypted)}),"call",meta).await?;
    if outer.get("type").and_then(Value::as_str)!=Some("result") || outer.get("seq").and_then(Value::as_u64)!=Some(seq as u64){return Err("加密接口响应不匹配".into());}
    let cipher=unb64_url(outer.get("ciphertext").and_then(Value::as_str).ok_or("加密接口响应缺失")?)?;
    let decoded=s.res.decrypt(Nonce::from_slice(&iv),Payload{msg:&cipher,aad:&aad("res")}).map_err(|_|"响应认证失败")?;
    let inner:Value=serde_json::from_slice(&decoded).map_err(|_|"加密响应格式无效")?;
    let status=inner.get("status").and_then(Value::as_u64).filter(|v|(100..=599).contains(v)).ok_or("加密响应状态无效")? as u16;
    let bytes=unb64_std(inner.get("body").and_then(Value::as_str).ok_or("响应正文缺失")?)?;
    let text=std::str::from_utf8(&bytes).map_err(|_|"响应正文格式无效")?;
    if let Ok(mut d)=meta.lock(){d["outer_status"]=d["status"].clone();d["status"]=json!(status);d["protocol"]=json!(PROTOCOL);}
    // Save only a cryptographically verified and correctly decoded session.
    s.seq=seq;*slot=Some(s);
    parse_response(status,text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn uses_only_advertised_routes(){
        let html=r#"<script>window.config={"encryptedAPIRoutes":{"public":["GET /api/videos"],"user":["POST /api/account/loginByPassword"]}}</script>"#;
        let t=parse_routes(html).unwrap();
        assert_eq!(choose_scope(&t,"GET","/api/videos?page=1"),Some("public"));
        assert_eq!(choose_scope(&t,"POST","/api/account/loginByPassword"),Some("user"));
        assert_eq!(choose_scope(&t,"POST","/api/videos"),None);
        assert_eq!(choose_scope(&t,"GET","/api/unlisted"),None);
        assert!(trusted_origin("https://example.org").is_err());
    }
    #[test] fn refuses_retired_gateway_and_redacts_body(){
        assert_eq!(parse_response(503,r#"{"msg":"接口已停用"}"#),Err("HTTP 503: 接口已停用".into()));
        assert_eq!(parse_response(503,r#"{"msg":"secret"}"#),Err("HTTP 503".into()));
        assert_eq!(parse_response(403,"secret"),Err("HTTP 403".into()));
    }
    #[test] fn session_nonce_is_unique_for_each_sequence(){
        assert_ne!(nonce(1),nonce(2));assert_eq!(nonce(1).len(),12);
    }
}
