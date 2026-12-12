const fs = require("node:fs");
const Module = require("node:module");
const { transpileTypeScript } = require("../../scripts/typescript_source_tools.cjs");

// Each Node test file has its own process. Only API mock tests need Vite's raw module manifests.
for (const extension of [".ts", ".tsx"]) {
  require.extensions[extension] = (module, filename) => {
    module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
  };
}

const resolveFilename = Module._resolveFilename;
Module._resolveFilename = function (request, parent, isMain, options) {
  if (typeof request === "string" && request.endsWith(".toml?raw")) {
    return `${resolveFilename.call(this, request.slice(0, -4), parent, isMain, options)}?raw`;
  }
  return resolveFilename.call(this, request, parent, isMain, options);
};
require.extensions[".toml?raw"] = (module, filename) => {
  module.exports = fs.readFileSync(filename.slice(0, -4), "utf8");
};
