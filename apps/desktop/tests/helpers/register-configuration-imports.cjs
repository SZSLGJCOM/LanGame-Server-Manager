const { registerTypeScript } = require("./register-typescript.cjs");

// These Node tests load the real settings registry without Vite. Register source
// extensions before styles so imports with no extension resolve to components.
registerTypeScript({ jsx: true });
require.extensions[".css"] = () => {};
