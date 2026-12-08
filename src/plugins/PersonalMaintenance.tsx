import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore } from "../store";
import { useHost } from "./HostContext";
import { platform, APP_VERSION } from "../environment";
import { probeMediaCapabilities } from "./mediaCapabilities";
import { clearFaults, snapshotFaults, faultLabels, mediaFault, recordLocalMediaFault, selfTestWav } from "./personalDiagnostics";

type Prefs = { schema: 1; theme: "light" | "dark"; muteOnStartup: boolean; autoNext: boolean };
export function parsePersonalPrefs(text: string): Prefs {
  if (text.length > 4096) throw new Error("偏好文件过大");
  const p: unknown = JSON.parse(text);
  if (!p || typeof p !== "object" || Array.isArray(p)) throw new Error("偏好格式无效");
  const x = p as Record<string, unknown>;
  if (Object.keys(x).sort().join(",") !== "autoNext,muteOnStartup,schema,theme" ||
      x.schema !== 1 || (x.theme !== "light" && x.theme !== "dark") ||
      typeof x.muteOnStartup !== "boolean" || typeof x.autoNext !== "boolean") throw new Error("偏好格式无效");
  return { schema: 1, theme: x.theme, muteOnStartup: x.muteOnStartup, autoNext: x.autoNext };
}
export default function PersonalMaintenance() {
  const app = useStore(), host = useHost();
  const [text, setText] = useState(""), [preview, setPreview] = useState<Prefs | null>(null);
  const [status, setStatus] = useState(""), [media, setMedia] = useState<{url:string; name:string; audio:boolean} | null>(null);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState("");
  const [testState,setTestState]=useState<"not_run"|"ready"|"played"|"failed">("not_run");
  const testUrl=useRef<string|null>(null);
  const [sample,setSample]=useState<string|null>(null);
  useEffect(()=>()=>{if(testUrl.current)URL.revokeObjectURL(testUrl.current);},[]);
  const beginTest=()=>{
    if(testUrl.current)URL.revokeObjectURL(testUrl.current);
    const bytes=selfTestWav();
    const url=URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer],{type:"audio/wav"}));
    testUrl.current=url;setSample(url);setTestState("ready");setReport("");
  };
  const generateReport=()=>{
    const capability=probeMediaCapabilities();
    setReport(JSON.stringify({schema:1,appVersion:APP_VERSION,platform,online:navigator.onLine,
      capabilities:capability,localAudioTest:testState,errors:snapshotFaults()},null,2));
  };
  const onMediaError=(e:React.SyntheticEvent<HTMLMediaElement>)=>{
    const code=e.currentTarget.error?.code;recordLocalMediaFault(code);setStatus(faultLabels[mediaFault(code)]);
  };
  const urlRef = useRef<string | null>(null);
  useEffect(() => () => { if (urlRef.current) URL.revokeObjectURL(urlRef.current); }, []);
  const select = (file?: File) => {
    if (urlRef.current) URL.revokeObjectURL(urlRef.current);
    urlRef.current = null; setMedia(null); setStatus("");
    if (!file) return;
    if (!(file.type.startsWith("video/") || file.type.startsWith("audio/") || /\.(mp4|m4v|mov|webm|mp3|m4a|wav|ogg)$/i.test(file.name))) {setStatus("请选择音视频文件");return;}
    const url = URL.createObjectURL(file); urlRef.current = url;
    setMedia({url,name:file.name,audio:file.type.startsWith("audio/") || /\.(mp3|m4a|wav|ogg)$/i.test(file.name)});
  };
  const folder = async (kind: "data" | "tools") => {
    if (busy) return;
    setBusy(true); setStatus("");
    try { await invoke("maintenance_open_folder", { kind }); }
    catch { setStatus("无法打开维护目录，请在 macOS 应用中重试"); }
    finally { setBusy(false); }
  };
  const btn = "rounded-md bg-s3 px-3 py-2 text-xs text-on hover:bg-s1 disabled:opacity-50";
  return <div className="px-3.5 py-3 space-y-3 text-xs text-on">
    <h3 className="font-semibold">本地媒体</h3>
    <p className="text-mut">选择自己的音视频；文件不会上传或加入第三方来源。</p>
    <input aria-label="打开本地媒体" type="file" accept="video/*,audio/*,.m4v" onChange={e=>{select(e.currentTarget.files?.[0]);e.currentTarget.value="";}}/>
    {media && <div className="space-y-2"><p className="break-all">{media.name}</p>{media.audio ? <audio key={media.url} src={media.url} controls preload="metadata" onError={onMediaError}/> : <video key={media.url} src={media.url} controls playsInline preload="metadata" className="w-full max-h-64 bg-black" onError={onMediaError}/>}<button className={btn} onClick={()=>select()}>关闭媒体</button></div>}
    <h3 className="font-semibold">偏好备份</h3>
    <p className="text-mut">仅保存外观、启动静音、自动下一条。不会导出账号、代理、插件或权限。</p>
    <div className="flex flex-wrap gap-2"><button className={btn} onClick={()=>{setText(JSON.stringify({schema:1,theme:app.theme,muteOnStartup:app.muteOnStartup,autoNext:host.prefs.autoNext},null,2));setPreview(null);setStatus("请将下方文本保存到本地");}}>导出偏好</button><button className={btn} onClick={()=>{try{setPreview(parsePersonalPrefs(text));setStatus("请检查预览后确认");}catch{setPreview(null);setStatus("偏好格式无效");}}}>预览导入</button></div>
    <textarea aria-label="偏好备份文本" maxLength={4096} rows={4} value={text} onChange={e=>{setText(e.target.value);setPreview(null);}} className="w-full rounded bg-s1 p-2 font-mono"/>
    {preview && <div className="space-y-2"><p>外观：{preview.theme==="dark"?"深色":"浅色"} · 启动静音：{preview.muteOnStartup?"是":"否"} · 自动下一条：{preview.autoNext?"是":"否"}</p><button className={btn} onClick={()=>{app.setTheme(preview.theme);app.setMuteOnStartup(preview.muteOnStartup);host.setPrefs({autoNext:preview.autoNext});setPreview(null);setStatus("偏好已应用");}}>确认导入</button></div>}
    {platform==="macos" && <><h3 className="font-semibold">完整备份与诊断</h3><p className="text-mut">先打开工具目录。退出应用后再备份；完整系统数据另用 Time Machine。工具不会自动恢复或覆盖。</p><div className="flex flex-wrap gap-2"><button className={btn} disabled={busy} onClick={()=>void folder("data")}>打开应用数据</button><button className={btn} disabled={busy} onClick={()=>void folder("tools")}>打开维护工具</button></div></>}
    <h3 className="font-semibold">跨设备故障诊断</h3>
    <p className="text-mut">区分内容准备、浏览及本地媒体错误。报告仅包含错误分类、状态码、系统平台及播放能力，不含地址、账号、内容名称或日志原文。错误码可能由插件提供，不一定是实际 HTTP 响应。</p>
    <div className="flex flex-wrap gap-2"><button className={btn} onClick={beginTest}>生成本地音频自检</button><button className={btn} onClick={generateReport}>生成诊断报告</button><button className={btn} onClick={()=>{clearFaults();setReport("");}}>清除本次错误记录</button></div>
    {sample&&<div><audio key={sample} src={sample} controls onEnded={()=>{setTestState("played");setReport("");}} onError={()=>{setTestState("failed");setReport("");}}/><p>播放一秒测试音，完成后生成报告。状态：{testState==="played"?"已播放完毕":testState==="failed"?"失败":"待播放"}</p></div>}
    {report&&<><textarea aria-label="诊断报告" readOnly rows={9} value={report} className="w-full rounded bg-s1 p-2 font-mono"/><button className={btn} onClick={()=>{void navigator.clipboard.writeText(report).then(()=>setStatus("已复制报告")).catch(()=>setStatus("复制失败，请手动选中报告文本"));}}>复制报告</button></>}
    <h3 className="font-semibold">应用更新</h3><p className="text-mut">本独立版本尚无正式更新渠道。不会把旧版 HGhub 或上游发行包识别成可安装更新。</p>
    {status && <p role="status" className="break-words text-mut">{status}</p>}
  </div>;
}
