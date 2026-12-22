// Enforces the module rules in design.md, section 2.1.
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, normalize, relative } from "node:path";

const root = join(import.meta.dirname, "src");
const shared = ["dom.ts"];
const allowed = {
  api: [],
  documents: ["api"],
  workbench: ["api", "documents"],
  features: ["api", "documents", "workbench"],
  viewers: ["api", "documents", "workbench"],
};
const problems = [];

for (const file of readdirSync(root, { recursive: true }).filter((f) => f.endsWith(".ts"))) {
  const [layer, unit] = file.split("/");
  const text = readFileSync(join(root, file), "utf8");
  const imports = [...text.matchAll(/(?:from|import)\s*\(?\s*["']([^"']+)["']/g)].map((m) => m[1]);
  for (const target of imports) {
    if (target.startsWith("@tauri-apps/") && layer !== "api") {
      problems.push(`${file}: only api may import ${target}`);
    }
    if (target.startsWith("@codemirror/") && !file.startsWith("viewers/markdown/")) {
      problems.push(`${file}: only viewers/markdown may import ${target}`);
    }
    // main.ts ties everything together.
    if (!target.startsWith(".") || !(layer in allowed)) continue;
    const path = relative(root, normalize(join(root, dirname(file), target)));
    const [toLayer, toUnit] = path.split("/");
    if (shared.includes(`${path.replace(/\.ts$/, "")}.ts`)) continue;
    const sameUnit = toLayer === layer && (!["features", "viewers"].includes(layer) || toUnit === unit);
    if (!sameUnit && !allowed[layer].includes(toLayer)) {
      problems.push(`${file}: ${layer} may not import ${path}`);
    }
  }
}
if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
