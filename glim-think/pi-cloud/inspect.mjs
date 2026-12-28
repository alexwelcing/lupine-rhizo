import { client, inventory } from "./account.mjs";
try {
  await inventory(client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN));
} catch (error) {
  console.error(["No visible Access applications", "Access application or operator policy requires review"].includes(error.message) ? error.message : "Preflight incomplete");
  process.exitCode = 1;
}
