const invoke =
  (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) ||
  (window.__TAURI__ && window.__TAURI__.invoke) ||
  null;

const state = {
  status: null,
  config: null,
  ifaces: [],
  busy: false,
  initialized: false,
  theme: "system",
  ifaceSig: "",
  panel: null, // null | "diag" | "logs"
  panelText: "",
  lastDhcpTry: 0,
};

const THEME_ORDER = ["system", "light", "dark"];
const THEME_LABEL = {
  system: "跟随系统",
  light: "浅色",
  dark: "深色",
};
const THEME_ICON = {
  system:
    '<circle cx="12" cy="12" r="9"></circle><path d="M12 3v18"></path><path d="M12 7a5 5 0 0 1 0 10" fill="currentColor" stroke="none"></path>',
  light:
    '<circle cx="12" cy="12" r="4"></circle><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"></path>',
  dark: '<path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79Z"></path>',
};

const STATE_LABEL = {
  online: "已连接",
  authenticating: "认证中…",
  failed: "认证失败",
  degraded: "已认证（未获取 IP）",
  no_cable: "未检测到网线",
  disconnected: "未连接",
};

const $ = (id) => document.getElementById(id);

function call(method, args) {
  if (!invoke) return Promise.reject(new Error("Tauri API 不可用"));
  return invoke(method, args);
}

let noticeTimer = null;
function showNotice(text, isError = false, persistent = false) {
  const el = $("notice");
  $("noticeText").textContent = text;
  el.classList.toggle("error", isError);
  $("retryBtn").classList.toggle("hidden", !persistent);
  el.classList.remove("hidden");
  clearTimeout(noticeTimer);
  if (!persistent) {
    noticeTimer = setTimeout(() => el.classList.add("hidden"), 2500);
  }
}

function hideNotice() {
  if (!$("retryBtn").classList.contains("hidden")) {
    $("notice").classList.add("hidden");
  }
}

function applyTheme(theme) {
  const valid = THEME_ORDER.includes(theme) ? theme : "system";
  state.theme = valid;
  document.documentElement.dataset.theme = valid;
  const btn = $("themeBtn");
  $("themeIcon").innerHTML = THEME_ICON[valid];
  btn.title = `主题：${THEME_LABEL[valid]}（点击切换）`;
}

function formatUptime(sec) {
  if (!sec) return "";
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

function renderIfaces() {
  const select = $("ifaceSelect");
  const currentId = (state.config && state.config.iface_id) || "";
  const sig = JSON.stringify([currentId, state.ifaces]);
  if (sig === state.ifaceSig) return;
  state.ifaceSig = sig;

  select.innerHTML = "";
  const autoOpt = document.createElement("option");
  autoOpt.value = "";
  autoOpt.textContent = "自动选择";
  select.appendChild(autoOpt);

  for (const nic of state.ifaces) {
    const opt = document.createElement("option");
    opt.value = nic.id;
    opt.textContent = `${nic.name} (${nic.carrier ? "已插线" : "未插线"})`;
    select.appendChild(opt);
  }

  if (currentId && !state.ifaces.some((i) => i.id === currentId || i.name === currentId)) {
    const missing = document.createElement("option");
    missing.value = currentId;
    missing.textContent = `${currentId} (离线)`;
    select.appendChild(missing);
  }

  select.value = currentId;
}

function render() {
  const s = state.status || { state: "disconnected" };
  const c = state.config || {};
  const st = s.state || "disconnected";
  const online = st === "online";
  const active = online || st === "authenticating" || st === "degraded";

  const stateEl = $("stateText");
  stateEl.textContent = STATE_LABEL[st] || st;
  stateEl.dataset.state = st;

  $("uptime").textContent = online ? formatUptime(s.uptime) : "";

  const parts = [];
  if (s.iface_name) parts.push(s.iface_name);
  if (s.ipv4) parts.push(s.ipv4);
  const netEl = $("netInfo");
  netEl.textContent = parts.length ? parts.join("  ") : "—";
  netEl.dataset.copyable = s.ipv4 ? "true" : "false";
  netEl.title = s.ipv4 ? `点击复制 ${s.ipv4}` : "";

  const errEl = $("errorLine");
  if (s.last_error) {
    errEl.textContent = s.last_error;
    errEl.classList.remove("hidden");
  } else {
    errEl.textContent = "";
    errEl.classList.add("hidden");
  }

  const toggleBtn = $("toggleBtn");
  toggleBtn.disabled = state.busy;
  if (state.busy) {
    toggleBtn.textContent = "处理中…";
  } else if (st === "authenticating") {
    toggleBtn.textContent = "取消";
  } else if (online || st === "degraded") {
    toggleBtn.textContent = "断开";
  } else {
    toggleBtn.textContent = "连接";
  }
  toggleBtn.classList.toggle("primary", !active);

  $("password").placeholder = c.has_password ? "已保存，留空不修改" : "请输入密码";

  if (!state.initialized) {
    $("username").value = c.username || "";
    $("autoConnect").checked = c.auto_connect !== false;
    applyTheme(c.theme || "system");
    state.initialized = true;
  }

  renderIfaces();

  const ver = s.version ? `v${s.version}` : "v0.1.1";
  $("footLeft").textContent = s.mock ? `${ver} · 模拟` : ver;
}

async function refresh() {
  try {
    const [status, config, ifaces] = await Promise.all([
      call("get_status"),
      call("get_config"),
      call("list_interfaces"),
    ]);
    state.status = status;
    state.config = config;
    state.ifaces = Array.isArray(ifaces) ? ifaces : [];
    hideNotice();
    render();
    maybeTriggerDhcp(status);
  } catch (err) {
    showNotice(`后台服务未连接：${err}`, true, true);
  }
}

function maybeTriggerDhcp(s) {
  if (!s || s.mock || !s.iface_name || s.ipv4) return;
  const waitingIp =
    s.state === "degraded" ||
    (s.state === "authenticating" && s.last_error && s.last_error.includes("正在获取 IPv4"));
  if (!waitingIp) return;
  const now = Date.now();
  if (now - state.lastDhcpTry < 20000) return;
  state.lastDhcpTry = now;
  call("request_dhcp", { iface: s.iface_name }).catch(() => {});
}

async function saveCredentialsIfNeeded() {
  const username = $("username").value.trim();
  const password = $("password").value;
  const c = state.config || {};
  const changed = username !== (c.username || "") || password.length > 0;
  if (!changed) return;

  if (!username) throw new Error("请填写 NetID");
  if (!password && !c.has_password) throw new Error("请填写密码");

  await call("save_credentials", { username, password });
  $("password").value = "";
  state.config = { ...c, username, has_password: c.has_password || !!password };
}

async function onToggle() {
  if (state.busy) return;
  const st = (state.status && state.status.state) || "disconnected";
  state.busy = true;
  render();

  try {
    if (st === "online" || st === "authenticating" || st === "degraded") {
      await call("disconnect");
      showNotice("已断开");
    } else {
      await saveCredentialsIfNeeded();
      await call("connect");
      showNotice("已开始认证");
    }
    await refresh();
  } catch (err) {
    const msg = String(err.message || err);
    showNotice(msg, true);
    if (msg.includes("NetID")) $("username").focus();
    else if (msg.includes("密码")) $("password").focus();
  } finally {
    state.busy = false;
    render();
  }
}

async function onSave(event) {
  event.preventDefault();
  const username = $("username").value.trim();
  const password = $("password").value;
  const c = state.config || {};

  if (!username) {
    showNotice("请填写 NetID", true);
    $("username").focus();
    return;
  }
  if (!password && !c.has_password) {
    showNotice("请填写密码", true);
    $("password").focus();
    return;
  }

  try {
    await call("save_credentials", { username, password });
    await call("set_preferences", {
      patch: {
        auto_connect: $("autoConnect").checked,
        iface_id: $("ifaceSelect").value || null,
      },
    });
    $("password").value = "";
    showNotice("已保存");
    await refresh();
  } catch (err) {
    showNotice(String(err.message || err), true);
  }
}

async function onAutoChange(event) {
  try {
    await call("set_preferences", {
      patch: { auto_connect: event.target.checked },
    });
  } catch (err) {
    showNotice(String(err.message || err), true);
    event.target.checked = !event.target.checked;
  }
}

async function onIfaceChange(event) {
  const value = event.target.value || null;
  try {
    await call("set_preferences", { patch: { iface_id: value } });
    showNotice(value ? "已切换指定网卡" : "已设为自动选择");
    await refresh();
  } catch (err) {
    showNotice(String(err.message || err), true);
    state.ifaceSig = "";
    renderIfaces();
  }
}

/* Diagnostics / Logs plain panel */

function openPanel(kind) {
  state.panel = kind;
  state.panelText = "";
  $("panelTitle").textContent = kind === "diag" ? "网络诊断" : "运行日志";
  $("panel").classList.remove("hidden");
  loadPanel();
}

function closePanel() {
  state.panel = null;
  $("panel").classList.add("hidden");
}

async function loadPanel() {
  const body = $("panelBody");
  $("panelRefresh").disabled = true;
  body.textContent = state.panel === "diag" ? "正在检测…" : "正在读取…";
  try {
    if (state.panel === "diag") {
      const diag = await call("diagnose");
      state.panelText = diag.report || "无诊断结果";
      body.textContent = state.panelText;
    } else {
      const text = await call("get_logs", { lines: 120 });
      state.panelText = text || "";
      body.textContent = text && text.trim() ? text : "暂无日志";
      body.scrollTop = body.scrollHeight;
    }
  } catch (err) {
    body.textContent = `失败：${err}`;
  } finally {
    $("panelRefresh").disabled = false;
  }
}

async function copyText(text, okMsg) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    showNotice(okMsg);
  } catch {
    showNotice("复制失败", true);
  }
}

async function onThemeClick() {
  const btn = $("themeBtn");
  const next = THEME_ORDER[(THEME_ORDER.indexOf(state.theme) + 1) % THEME_ORDER.length];
  btn.classList.add("switching");
  setTimeout(() => {
    applyTheme(next);
    btn.classList.remove("switching");
  }, 110);
  try {
    await call("set_preferences", { patch: { theme: next } });
  } catch {
    // Keep silent on theme persistence errors to avoid noisy popups.
  }
}

$("toggleBtn").addEventListener("click", onToggle);
$("form").addEventListener("submit", onSave);
$("autoConnect").addEventListener("change", onAutoChange);
$("ifaceSelect").addEventListener("change", onIfaceChange);
$("themeBtn").addEventListener("click", onThemeClick);
$("githubBtn").addEventListener("click", () => {
  const btn = $("githubBtn");
  if (btn.disabled) return;
  btn.disabled = true;
  call("open_github").catch(() => {});
  setTimeout(() => {
    btn.disabled = false;
  }, 1500);
});
$("retryBtn").addEventListener("click", refresh);

$("togglePass").addEventListener("click", () => {
  const input = $("password");
  const show = input.type === "password";
  input.type = show ? "text" : "password";
  $("togglePass").textContent = show ? "隐藏" : "显示";
});

$("netInfo").addEventListener("click", () => {
  const ip = state.status && state.status.ipv4;
  if (ip) copyText(ip, `已复制 ${ip}`);
});

$("openDiag").addEventListener("click", () => openPanel("diag"));
$("openLogs").addEventListener("click", () => openPanel("logs"));
$("closePanel").addEventListener("click", closePanel);
$("panelRefresh").addEventListener("click", loadPanel);
$("panelCopy").addEventListener("click", () => {
  copyText(state.panelText, "已复制到剪贴板");
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && state.panel) closePanel();
});

applyTheme("system");
refresh();
setInterval(refresh, 1500);
