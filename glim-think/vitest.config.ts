import { defineConfig } from "vitest/config";
import { transform } from "esbuild";

// npm test checks all four TypeScript projects before running these tests.
// Vitest should execute each case once. Registering .test.ts as type tests
// also counts the same cases a second time in the test report.
export default defineConfig({
  plugins: [{
    name: "workspace-standard-decorators",
    enforce: "pre",
    async transform(source, id) {
      // Vite 8's Oxc currently preserves standard decorators that Node 22
      // cannot execute. Use the same lowering engine as the Worker bundle.
      if (!id.endsWith("/workspace/ResearchWorkspace.ts")) return;
      return transform(source, {
        loader: "ts", target: "es2022", format: "esm", sourcemap: "inline",
        sourcefile: id, tsconfigRaw: { compilerOptions: { experimentalDecorators: false } },
      });
    },
  }],
  test: {
    environment: "node",
    globals: false,
    testTimeout: 10_000,
    include: ["src/**/__tests__/**/*.test.{ts,tsx}"],
  },
});
