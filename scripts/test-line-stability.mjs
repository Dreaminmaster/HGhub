// Local iOS viewport fixture only. No remote routes are contacted.
import assert from "node:assert/strict";
import {createServer} from "vite";
import {chromium} from "playwright-core";
const vite=await createServer({server:{host:"127.0.0.1",port:0,strictPort:false}});
let browser;
try {
  await vite.listen();
  const origin=vite.resolvedUrls.local[0];
  browser=await chromium.launch({headless:true,executablePath:process.env.BROWSER_EXECUTABLE||undefined});
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,userAgent:"Mozilla/5.0 (iPhone; CPU iPhone OS 27_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile"});
  await page.route("**/*",r=>new URL(r.request().url()).origin===new URL(origin).origin?r.continue():r.abort());
  await page.goto(origin+"tests/line-stability.html");
  await page.getByRole("button",{name:"全部检测",exact:true}).click();
  await page.getByText("接口 404",{exact:true}).waitFor();
  await page.getByText("接口正常",{exact:true}).waitFor();
  const bad=page.getByRole("button",{name:/固定线路 2/});
  assert(await bad.isDisabled(),"failed route must not be selectable");
  assert(await page.getByRole("button",{name:/固定线路 1/}).isEnabled(),"healthy route remains usable");
  assert(await page.getByText("当前：huangguoai.com",{exact:true}).isVisible());
  const report=await page.evaluate(()=>window.lineFixture);
  assert(!report.history.includes("line_mirrors"),"must not fetch unverified mirrors");
  assert(!report.history.includes("line_set"),"probe must not change route");
  assert(report.diagnostic.includes("主线路正常，备用故障不影响当前使用"));
  console.log("PASS iOS line protection: healthy main, unavailable backup disabled, no mirror request, no route mutation");
}finally{await browser?.close();await vite.close();}
