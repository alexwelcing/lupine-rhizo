import { client, inventory } from "./account.mjs";
try {
  await inventory(client(process.env.CLOUDFLARE_ACCOUNT_ID, process.env.CLOUDFLARE_API_TOKEN));
} catch (error) {
  console.error(error.message === "Access application or operator policy requires review" ? error.message : "Preflight incomplete");
  process.exitCode = 1;
}
