//! iOS-only reliable release discovery and route recovery rules.
use serde_json::{json,Value};
use std::time::Duration;

pub fn release_version(tag:&str)->Option<([u64;3],bool,String)>{
    let (raw,candidate)=if let Some(v)=tag.strip_prefix("ios-candidate-"){(v,true)}
        else if let Some(v)=tag.strip_prefix('v').and_then(|t|t.strip_suffix("-ios")){(v,false)}
        else{return None;};
    let nums=raw.split('.').map(str::parse::<u64>).collect::<Result<Vec<_>,_>>().ok()?;
    if nums.len()!=3 || raw.len()>32{return None;}
    let v=[nums[0],nums[1],nums[2]];
    let canonical=format!("{}.{}.{}",v[0],v[1],v[2]);
    if raw!=canonical{return None;}
    Some((v,candidate,canonical))
}
pub fn choose_update(releases:&Value,current:&str)->Value{
    let mut best:Option<([u64;3],bool,Value)>=None;
    for r in releases.as_array().into_iter().flatten(){
        if r.get("draft").and_then(Value::as_bool)!=Some(false){continue;}
        let Some(tag)=r.get("tag_name").and_then(Value::as_str) else{continue;};
        let Some((v,candidate,version))=release_version(tag) else{continue;};
        if candidate != r.get("prerelease").and_then(Value::as_bool).unwrap_or(false){continue;}
        let name=format!("HGhub_{version}_ios.ipa");
        let url=format!("https://github.com/Dreaminmaster/HGhub/releases/download/{tag}/{name}");
        let asset=r.get("assets").and_then(Value::as_array).is_some_and(|a|a.iter().any(|a|
            a.get("name").and_then(Value::as_str)==Some(name.as_str()) &&
            a.get("browser_download_url").and_then(Value::as_str)==Some(url.as_str()) &&
            a.get("size").and_then(Value::as_u64).is_some_and(|n|n>0)));
        if !asset{continue;}
        if best.as_ref().is_some_and(|(old,preview,_)|*old>v || (*old==v && (!*preview || candidate))){continue;}
        let current_v=release_version(&format!("v{current}-ios")).map(|t|t.0).unwrap_or([0;3]);
        let notes=r.get("body").and_then(Value::as_str).unwrap_or("").chars().take(800).collect::<String>();
        best=Some((v,candidate,json!({"current":current,"latest":version,"tag":tag,"has_update":v>current_v,
            "available":true,"prerelease":candidate,"url":format!("https://github.com/Dreaminmaster/HGhub/releases/tag/{tag}"),
            "download_url":url,"published_at":r.get("published_at"),"name":r.get("name"),"notes":notes})));
    }
    best.map(|(_,_,value)|value).unwrap_or_else(||json!({"current":current,"latest":"","has_update":false,"available":false,"url":"https://github.com/Dreaminmaster/HGhub/releases"}))
}

// Only truly transient transport loss, not any HTTP response or integrity/access denial.
pub fn can_retry_read(method:&str,has_body:bool,has_token:bool,error:&str)->bool{
    if method!="GET" || has_body || has_token || error.starts_with("HTTP "){return false;}
    let e=error.to_ascii_lowercase();
    if ["证书","认证","拒绝","禁止","停用","certificate","tls","ssl","authorization","forbidden","private","redirect"].iter().any(|s|e.contains(s)){return false;}
    ["timeout","timed out","connect","connection","dns","network","tunnel","请求超时","连接失败","连接超时","网络响应读取失败","解析失败","解析超时"].iter().any(|s|e.contains(s))
}
pub fn cooldown_for_status(status:Option<u16>,ok:bool,retired:bool)->Option<Duration>{
    if ok{return None;}
    if retired||matches!(status,Some(404|410)){return Some(Duration::from_secs(300));}
    if matches!(status,Some(408|429|500..=599)){return Some(Duration::from_secs(30));}
    Some(Duration::from_secs(15))
}

#[cfg(test)]
mod tests{
    use super::*;
    fn rel(tag:&str,v:&str,preview:bool,ipa:bool)->Value{
        let name=format!("HGhub_{v}_ios.ipa");
        json!({"draft":false,"tag_name":tag,"prerelease":preview,"assets":if ipa{vec![json!({"name":name,"browser_download_url":format!("https://github.com/Dreaminmaster/HGhub/releases/download/{tag}/{name}"),"size":10})]}else{vec![]}})
    }
    #[test]fn only_verified_ios_assets_and_versions(){
        let v=json!([rel("v99.0.0-macos","99.0.0",false,true),rel("ios-candidate-1.2.13","1.2.13",true,true),rel("v1.2.12-ios","1.2.12",false,true),rel("ios-candidate-1.2.14","1.2.14",true,false)]);
        let r=choose_update(&v,"1.2.12");assert_eq!(r["latest"],"1.2.13");assert_eq!(r["has_update"],true);
        assert_eq!(r["prerelease"],true);
        assert_eq!(choose_update(&v,"1.2.13")["has_update"],false);
    }
    #[test]fn no_external_download_or_draft(){
        let mut a=rel("ios-candidate-1.2.19","1.2.19",true,true);
        a["assets"][0]["browser_download_url"]=json!("https://example.org/fake.ipa");
        let mut b=rel("v1.2.20-ios","1.2.20",false,true);b["draft"]=json!(true);
        assert_eq!(choose_update(&json!([a,b]),"1.2.13")["available"],false);
    }
    #[test]fn retry_only_anonymous_read_on_transport_failure(){
        assert!(can_retry_read("GET",false,false,"connect timeout"));
        for e in ["HTTP 503","HTTP 403","接口已停用","证书校验失败","TLS connection failed","响应认证失败"]{assert!(!can_retry_read("GET",false,false,e));}
        assert!(!can_retry_read("POST",true,false,"connect timeout"));
        assert!(!can_retry_read("GET",false,true,"connect timeout"));
    }
    #[test]fn broken_backup_cools_down_without_hiding_success(){
        assert_eq!(cooldown_for_status(Some(404),false,false),Some(Duration::from_secs(300)));
        assert_eq!(cooldown_for_status(Some(503),false,false),Some(Duration::from_secs(30)));
        assert_eq!(cooldown_for_status(Some(200),true,false),None);
    }
}
