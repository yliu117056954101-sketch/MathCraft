// MathCraft · WPS 加载项功能区回调（按 WPS 开放平台 / wps-jsapi 官方无框架示例的写法）
// 实测（WPS 12.1.0.30321 个人版，publish 模式 + publish.xml）：功能区可加载；
// 注意 GetUrlPath() 不是内置函数，需自行按 document.location 计算（官方模板放在 js/util.js 里）。

var MC_BASE_URL = "http://127.0.0.1:8799";

function GetUrlPath() {
  if (MC_BASE_URL) return MC_BASE_URL;
  let e = document.location.toString();
  if (-1 != (e = decodeURI(e)).indexOf("/")) {
    e = e.substring(0, e.lastIndexOf("/"));
  }
  return e;
}

/** 功能区大按钮图标（ribbon.xml button getImage）：按官方模板写法返回相对加载项根目录的图标路径 */
function GetImage(control) {
  try {
    var id = control && control.Id;
    if (id === "btnOpenFormulaEditor") return "images/formula.svg";
  } catch (e) {}
  return "images/formula.svg";
}

/** 功能区加载完成（ribbon.xml onLoad） */
function OnAddinLoad(ribbonUI) {
  try {
    if (typeof window.Application !== "undefined" && window.Application) {
      if (typeof window.Application.ribbonUI !== "object") {
        window.Application.ribbonUI = ribbonUI;
      }
      if (typeof window.Application.Enum !== "object") {
        window.Application.Enum = { msoCTPDockPositionLeft: 0, msoCTPDockPositionRight: 2 };
      }
    }
  } catch (e) {}
  return true;
}

/** 「MathCraft → 插入/编辑公式」按钮：打开（或显示）右侧任务窗格里的公式编辑器 */
function OnOpenFormulaEditor() {
  try {
    const app = window.Application || (window.wps && window.wps.WpsApplication ? window.wps.WpsApplication() : null);
    if (!app) {
      alert("MathCraft：未获取到 WPS Application 对象，无法打开公式编辑器");
      return;
    }
    // 复用已创建的任务窗格
    let tsId = null;
    try {
      tsId = app.PluginStorage.getItem("mc_taskpane_id");
    } catch (e) {}
    if (tsId) {
      try {
        const tp = app.GetTaskPane(tsId);
        if (tp) {
          tp.Visible = true;
          return;
        }
      } catch (e) {}
    }
    const tp = app.CreateTaskPane(GetUrlPath() + "/taskpane.html");
    try {
      app.PluginStorage.setItem("mc_taskpane_id", tp.ID);
    } catch (e) {}
    try {
      tp.DockPosition = 2; // msoCTPDockPositionRight（枚举值 2）
    } catch (e) {}
    tp.Visible = true;
    try {
      tp.Width = 400; // 实测：必须在 Visible=true 之后设置才生效
    } catch (e) {}
  } catch (e) {
    try {
      alert("MathCraft 打开公式编辑器失败：" + (e && e.message ? e.message : e));
    } catch (e2) {}
  }
}

function OnAddinLoadDone() {
  return true;
}
