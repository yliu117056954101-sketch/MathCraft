// MathCraft · WPS 加载项入口脚本：官方约定由 main.js 引入各接口 JS（ribbon.js 等）
(function () {
  var s = document.createElement("script");
  s.src = "http://127.0.0.1:8799/js/ribbon.js";
  (document.head || document.documentElement).appendChild(s);
})();
