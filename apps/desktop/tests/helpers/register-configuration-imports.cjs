const fs = require("node:fs");
const { transpileTypeScript } = require("../../scripts/typescript_source_tools.cjs");

// These Node tests load the real settings registry without Vite. Register source
// extensions before styles so imports with no extension resolve to components.
for (const extension of [".ts", ".tsx"]) {
  require.extensions[extension] = (module, filename) => {
    module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  };
}
require.extensions[".css"] = () => {};
