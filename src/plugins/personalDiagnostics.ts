// In-memory, bounded diagnostics. Never retain request parameters or raw error messages.
export type Phase = "browse" | "prepare" | "local_media" | "other";
export type Fault = { phase: Phase; category: string; httpStatus: number | null; count: number };
const events: Fault[] = [];
const statuses = new Set([400,401,403,404,405,407,410,429,451,500,502,503,504]);
export function classifyFault(error: unknown): Pick<Fault,"category"|"httpStatus"> {
  const e = error && typeof error === "object" ? error as Record<string,unknown> : {};
  const code = typeof e.code === "string" ? e.code : "";
  if (code === "CANCELLED") return {category:"cancelled",httpStatus:null};
  if (["AUTH_REQUIRED","AUTH_INVALID","AUTH_EXPIRED","CONTENT_LOCKED"].includes(code)) return {category:"access_denied",httpStatus:null};
  const details = e.details && typeof e.details === "object" ? e.details as Record<string,unknown> : {};
  const message = typeof error === "string" ? error : typeof e.message === "string" ? e.message : "";
  // Do not mistake a number in a media identifier or URL for an HTTP response.
  const match = /(?:^|[\s(（:：])HTTP(?:\s+(?:status|error))?\s*[:：]?\s*([45]\d{2})(?!\d)/i.exec(message.slice(0,2048));
  const raw = [e.status,details.status,details.httpStatus,match ? Number(match[1]) : null].find(x=>typeof x==="number"&&statuses.has(x));
  const status = typeof raw === "number" ? raw : null;
  const category = status === 404 || status === 410 ? "resource_unavailable" :
    status === 504 ? "gateway_timeout" : status === 502 || status === 503 || status === 500 ? "server_error" :
    status === 429 ? "rate_limited" : status !== null && [401,403,407,451].includes(status) ? "access_denied" :
    status !== null ? "http_error" : code === "TIMEOUT" ? "client_timeout" :
    code === "NETWORK" ? "network_error" : code === "NOT_FOUND" ? "not_found_unconfirmed" :
    code === "RATE_LIMITED" ? "rate_limited" : code === "UNSUPPORTED" ? "unsupported" : "unknown";
  return {category,httpStatus:status};
}
export function requestPhase(action:string, method:unknown): Phase {
  if (["media.prepare","media.refresh","article.prepare","live.prepare"].includes(action)) return "prepare";
  if (action==="call" && typeof method==="string" && /^(search|home|catalog)\./.test(method)) return "browse";
  return "other";
}
function append(phase:Phase, category:string, httpStatus:number|null) {
  if (category==="cancelled") return;
  const last=events[events.length-1];
  if(last?.phase===phase && last.category===category && last.httpStatus===httpStatus){last.count=Math.min(last.count+1,999);return;}
  events.push({phase,category,httpStatus,count:1});
  if(events.length>20)events.shift();
}
export function recordFault(phase:Phase,error:unknown){const f=classifyFault(error);append(phase,f.category,f.httpStatus);}
export function mediaFault(code:number|undefined) {
  return code===1?"media_aborted":code===2?"media_read_error":code===3?"media_decode_error":code===4?"media_unsupported":"media_unknown";
}
export function recordLocalMediaFault(code:number|undefined){append("local_media",mediaFault(code),null);}
export function snapshotFaults(){return events.map(e=>({...e}));}
export function clearFaults(){events.length=0;}
export const faultLabels:Record<string,string> = {resource_unavailable:"资源不可用",gateway_timeout:"远端网关超时",server_error:"远端服务错误",rate_limited:"服务限流",access_denied:"访问被拒绝",http_error:"HTTP 请求错误",client_timeout:"客户端请求超时",network_error:"网络错误",not_found_unconfirmed:"资源未找到（未确认 HTTP 状态）",unsupported:"功能不支持",unknown:"未分类错误",media_aborted:"媒体读取取消",media_read_error:"媒体读取错误",media_decode_error:"设备解码失败",media_unsupported:"格式或编码不支持",media_unknown:"未分类媒体错误"};
// Original, synthetic PCM WAV; no network or content source involved.
export function selfTestWav(): Uint8Array {
  const rate=16000, samples=rate, out=new Uint8Array(44+samples*2), d=new DataView(out.buffer);
  const text=(i:number,s:string)=>{for(let j=0;j<s.length;j++)out[i+j]=s.charCodeAt(j);};
  text(0,"RIFF");d.setUint32(4,out.length-8,true);text(8,"WAVE");text(12,"fmt ");d.setUint32(16,16,true);
  d.setUint16(20,1,true);d.setUint16(22,1,true);d.setUint32(24,rate,true);d.setUint32(28,rate*2,true);d.setUint16(32,2,true);d.setUint16(34,16,true);
  text(36,"data");d.setUint32(40,samples*2,true);
  for(let i=0;i<samples;i++){const envelope=Math.min(1,i/400,(samples-i)/400);d.setInt16(44+i*2,Math.round(2500*envelope*Math.sin(2*Math.PI*440*i/rate)),true);}
  return out;
}
