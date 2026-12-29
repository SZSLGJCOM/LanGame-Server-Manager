const fs = require("node:fs");
const Module = require("node:module");
const { registerTypeScript } = require("./register-typescript.cjs");

registerTypeScript({ jsx: true });

// Only API mock tests need Vite's raw module manifests.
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
