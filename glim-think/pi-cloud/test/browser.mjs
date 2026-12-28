import { chromium } from "playwright-core";

export async function launch(t) {
  const browser = await chromium.launch(process.env.CHROME_BIN ?
    { executablePath: process.env.CHROME_BIN } : { channel: "chrome" });
  t.after(() => browser.close());
  return browser;
}
