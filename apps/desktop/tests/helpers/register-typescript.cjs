const fs = require("node:fs");
const { transpileTypeScript } = require("../../scripts/typescript_source_tools.cjs");

function compileTypeScript(module, filename) {
  module._compile(transpileTypeScript(fs.readFileSync(filename, "utf8"), filename), filename);
}

// Node runs each test file in its own process. Leave asset and mock imports to their fixtures.
function registerTypeScript({ jsx = false } = {}) {
  require.extensions[".ts"] = compileTypeScript;
  if (jsx) require.extensions[".tsx"] = compileTypeScript;
}

module.exports = { registerTypeScript };
