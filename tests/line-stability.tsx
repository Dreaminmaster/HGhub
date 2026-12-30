import React from "react";
import { createRoot } from "react-dom/client";
import LinePicker from "../src/components/LinePicker";
import { AppProvider } from "../src/store";
import { describeNetworkDiagnostic } from "../src/api";
import "../src/index.css";

const main="https://huangguoai.com", backup="https://huangguoai.ai";
const history:string[]=[];
Object.assign(window,{
  lineFixture:{history,diagnostic:describeNetworkDiagnostic({host:"huangguoai.com",http:{status:200},api:{ok:true},proxy:{mode:"warp",warp_running:true,warp_egress:{ok:true,colo:"SYD"}},backup:{api:{ok:false,status:404}}})},
  __TAURI_INTERNALS__:{invoke(cmd:string,args:Record<string,unknown>={}){
      history.push(cmd);
      if(cmd==="app_boot")return Promise.resolve({user:null,logged_in:false,base:main});
      if(cmd==="debug_log")return Promise.resolve();
      if(cmd==="line_state")return Promise.resolve({base:main,default:main,fixed:[{name:"固定线路 1",url:main},{name:"固定线路 2",url:backup}]});
      if(cmd==="line_probe")return Promise.resolve((args.urls as string[]).map(url=>({url,ok:url===main,website_ok:true,status:200,ms:20,api:{ok:url===main,status:url===main?200:404}})));
      if(cmd==="line_set")return Promise.reject("unexpected failed-line switch");
      if(cmd==="line_mirrors")return Promise.reject("iOS must not fetch unverifiable mirrors");
      return Promise.resolve(null);
  }}
});
createRoot(document.querySelector("#root")!).render(<AppProvider><LinePicker open onClose={()=>{}}/></AppProvider>);
