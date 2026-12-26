const esc = (s) =>
  String(s ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
const paths = {
  links:
    "M10 13a5 5 0 0 0 7 0l4-4a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7 0l-4 4a5 5 0 0 0 7 7l2-2",
  share:
    "M5 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6M18 2a3 3 0 1 0 0 6 3 3 0 1 0 0-6M18 16a3 3 0 1 0 0 6 3 3 0 1 0 0-6M8 11l7-5M8 13l7 5",
  more: "M4 6h16M4 12h16M4 18h16",
  analyze: "M3 21h18M5 17V9m7 8V3m7 14v-5",
  Overview: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  Memory:
    "M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
  Network: "M2 12h5l3-8 4 16 3-8h5",
  CTF: "M8 5l-6 7 6 7m8-14 6 7-6 7M14 3l-4 18",
  Disk: "M3 14l3-10h12l3 10v6H3zm0 0h18M7 17h.1m3 0h.1",
  Logs: "M5 2h10l4 4v16H5zM9 9h6M9 13h6M9 17h4",
  Security: "M12 2l8 3v6q0 7-8 11-8-4-8-11V5zM8 11l3 3 5-5",
  Dev: "M2 4h20v16H2zM6 9l3 3-3 3m6 0h5",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6",
  moon: "M21 14A9 9 0 0 1 10 3a9 9 0 1 0 11 11z",
  sun: "M17 12a5 5 0 1 0-10 0 5 5 0 1 0 10 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  refresh: "M20 11a8 8 0 1 0-2 7M20 4v7h-7",
  host: "M2 4h20v13H2zM8 21h8m-4-4v4",
  memory:
    "M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
  ports: "M9 2h6v6H9zM2 16h6v6H2zM16 16h6v6h-6zM12 8v4M5 16v-4h14v4",
  copy: "M8 8h12v14H8zM4 16V3h11",
  upload: "M12 16V3m-5 5 5-5 5 5M3 15v6h18v-6",
  play: "M7 4l12 8-12 8z",
  plus: "M12 4v16M4 12h16",
  clean:
    "M12 3l1.8 4.6L18.5 9l-4.7 1.4L12 15l-1.8-4.6L5.5 9l4.7-1.4zM5 18l.9 2.1L8 21l-2.1.9L5 24l-.9-2.1L2 21l2.1-.9z",
  shield: "M12 2l7 3v6q0 6.5-7 10.5Q5 17.5 5 11V5z",
};
const icon = (k) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[k]}"/></svg>`;
const badge = (k) => `<span class="badge">${icon(k)}</span>`;
let timer;
function snack(msg) {
  const a = document.querySelector("aside");
  const text = msg.startsWith("Export started · ")
    ? t("Export started") + msg.slice("Export started".length)
    : t(msg);
  a.replaceChildren(document.createTextNode(text));
  clearTimeout(timer);
  timer = setTimeout(() => (a.textContent = ""), 3000);
}
const fmt = (n) => {
  n = Number(n) || 0;
  let i = 0;
  while (n >= 1024 && i < 4) {
    n /= 1024;
    i++;
  }
  return Number(n.toFixed(1)) + " " + ["B", "KB", "MB", "GB", "TB"][i];
};
const fmtTime = (iso) => (iso ? new Date(iso).toLocaleTimeString() : "—");
const table = (headers, rows) =>
  `<div class="scroll"><table><thead><tr>${headers.map((h) => "<th>" + h + "</th>").join("")}</tr></thead><tbody>${rows.map((row) => "<tr>" + row.map((c) => "<td>" + c + "</td>").join("") + "</tr>").join("")}</tbody></table>${rows.length ? "" : `<p>${t("No matching entries")}</p>`}</div>`;
function chips(el, labels, active, fn) {
  el.replaceChildren();
  labels.forEach((v, n) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = v;
    b.className = "chip" + (active === n ? " active" : "");
    b.onclick = () => fn(n);
    el.append(b);
  });
}

const field = (name, label, placeholder = "", multi = false) =>
  `<label>${label}<${multi ? "textarea" : "input"} name="${name}" placeholder="${esc(placeholder)}">${multi ? "</textarea>" : ""}</label>`;
const input = (s = "Input", p = "") => field("input", s, p, true);
const local = field(
  "path",
  "Local file path",
  "Absolute path on this computer",
);
const upload = `<div class="row"><label class="file">${icon("upload")}Choose or drop file<input type="file"></label><small id="filename">Up to 4 MB</small></div>`;
const source = local + upload;
const folder = field(
  "path",
  "Directory path",
  "Absolute or relative to the working directory",
);
const select = (name, label, opts) =>
  `<label>${label}<select name="${name}">${opts
    .split(" ")
    .map((v) => "<option>" + v + "</option>")
    .join("")}</select></label>`;
function chart(values, title) {
  if (!values?.length) return "";
  if (values.length === 1) values = [values[0], values[0]];
  const peak = Math.max(...values, 0.00001);
  return `<h2>${title}</h2><svg class="chart" viewBox="0 0 500 140" preserveAspectRatio="none"><polyline fill="none" stroke="currentColor" stroke-width="2.5" points="${values.map((v, i) => [10 + (i * 480) / Math.max(1, values.length - 1), 130 - (120 * v) / peak].join(",")).join(" ")}"/></svg>`;
}
export {
  esc,
  icon,
  badge,
  snack,
  fmt,
  fmtTime,
  table,
  chips,
  field,
  input,
  source,
  folder,
  select,
  chart,
};

// Keep English registry labels stable for the CLI, routes and search aliases.
const zh = {
  Home: "首页",
  System: "系统",
  Vault: "保险库",
  Links: "链接",
  Studio: "工作室",
  Analyze: "分析",
  Share: "共享",
  More: "更多",
  Overview: "概览",
  Workspaces: "工作区",
  "All workspaces": "所有工作区",
  "Close drawer": "关闭工作区菜单",
  Language: "语言",
  "Switch to Chinese": "切换到英文",
  "Theme color": "主题色",
  "Toggle dark mode": "切换深色模式",
  "Google Blue": "谷歌蓝",
  Teal: "青绿色",
  "Forest Green": "森林绿",
  Violet: "紫罗兰色",
  "Keyboard shortcuts": "键盘快捷键",
  "Keyboard shortcuts (?)": "键盘快捷键 (?)",
  "Close shortcuts": "关闭快捷键说明",
  "Search commands": "搜索命令",
  "Search tools and commands": "搜索工具和命令",
  Tools: "工具",
  "Search tools": "搜索工具",
  or: "或",
  "Quick search": "快速搜索",
  "Select a result": "选择结果",
  "Open selection": "打开选中项",
  "Run current form": "提交当前表单",
  "Show shortcuts": "显示快捷键",
  "Close dialog": "关闭对话框",
  "Quick search and shortcut help work outside text fields.":
    "光标在输入框外时，可使用快速搜索和快捷键帮助。",
  " results · ↑ ↓ to select · Enter to open": " 个结果 · ↑ ↓ 选择 · Enter 打开",
  "No matching tools": "未找到匹配的工具",
  Favorites: "收藏夹",
  "Recent tools": "最近使用",
  Recent: "最近使用",
  "Select the star beside a tool to pin it here.":
    "点击工具旁的星标，即可将其固定在这里。",
  "Favorite ": "收藏 ",
  "Unfavorite ": "取消收藏 ",
  "Pinned ": "已固定 ",
  "Unpinned ": "已取消固定 ",
  Refresh: "刷新",
  "Updated ": "更新于 ",
  "Refresh failed": "刷新失败",
  "Smart Paste": "智能粘贴",
  "Local detection · No clipboard monitoring": "在本机识别 · 不监控剪贴板",
  "Paste a link, token, color, JSON or schedule…":
    "粘贴链接、令牌、颜色、JSON 或定时任务表达式…",
  "Open tool": "打开工具",
  "Open ": "打开 ",
  "No match yet": "暂未找到匹配的工具",
  "Local host": "本机信息",
  Memory: "内存",
  "Memory & Auto-Clean": "内存与自动清理",
  "Auto · ≥": "自动清理 · ≥",
  "Auto OFF": "自动清理已关闭",
  "RAM used": "内存使用率",
  "Clean now": "立即清理",
  Manage: "管理",
  "Disk usage": "磁盘使用情况",
  "Disk used": "磁盘使用率",
  used: "已使用",
  " CPUs": " 个逻辑处理器",
  " free of ": " 可用，共 ",
  "App ": "应用占用 ",
  Unavailable: "不可用",
  "Set up vault": "设置保险库",
  Locked: "已锁定",
  Unlocked: "已解锁",
  "LAN Share": "局域网共享",
  Active: "运行中",
  Offline: "离线",
  "Listening ports": "监听端口",
  "Filter port or process": "按端口或进程筛选",
  "Filter listening ports": "筛选监听端口",
  All: "全部",
  Port: "端口",
  Protocol: "协议",
  Address: "地址",
  Process: "进程",
  "No matching entries": "没有匹配的记录",
  "Companion tools": "配套工具",
  Installed: "已安装",
  "Not found": "未找到",
  "System details": "系统详情",
  "Reclaimed ": "已释放 ",
  "Cleanup complete": "清理完成",
  "Studio tool": "工作室工具",
  "JWT Sign & Verify": "JWT 签名与验签",
  "cURL to Code": "cURL 转代码",
  "PEM Key Inspector": "PEM 密钥检查",
  "X.509 Decoder": "X.509 解码",
  "Vault · Add / Import": "保险库 · 添加或导入",
  "Clean & Parse": "清理与解析",
  "Color & Contrast": "颜色与对比度",
  Timestamp: "时间戳",
  "Auto decode": "自动解码",
  "Docker Run to Compose": "Docker Run 转 Compose",
  "Protobuf Wire Decoder": "Protobuf 二进制解码",
  "PEM Key Inspector & Cert Matcher": "PEM 密钥检查与证书匹配",
  "Dev Certificate & CSR Generator": "开发证书与 CSR 生成",
  "Keypair Generator": "密钥对生成",
  "X.509 Certificate & CSR": "X.509 证书与 CSR",
  Copied: "已复制",
  "Copied to clipboard": "已复制到剪贴板",
  "Clipboard unavailable": "无法访问剪贴板",
  "Export started": "已开始导出",
  "Code copied": "已复制验证码",
  "Note copied": "已复制笔记",
  "URL copied": "已复制链接",
  "Data URI copied": "已复制数据 URI",
  "Failed to fetch": "无法连接到本地服务",
  "invalid or oversized JSON request": "JSON 请求无效或过大",
  Network: "网络",
  Duplicates: "重复文件",
  PowerRename: "批量重命名",
  "DNS Inspector": "DNS 检查",
  "MAC Address, EUI-64 & OUI": "MAC 地址、EUI-64 和 OUI",
  Chmod: "文件权限",
  "File Search": "文件搜索",
  "SHA256SUMS Manifest": "SHA256SUMS 校验清单",
  "IPv4/IPv6 Converter": "IPv4/IPv6 转换",
  "HTTP API Tester": "HTTP 接口测试",
  "Inspect & QR": "链接检查与二维码",
  "Media Fetcher": "媒体下载",
  "QR Studio": "二维码工作室",
  "CSV / TSV Explorer": "CSV / TSV 浏览器",
  "Dominant Color Palette": "主色提取",
  "Favicon ZIP & ICO": "网站图标 ZIP 与 ICO",
  "JSONPath Query": "JSONPath 查询",
  "Structural JSON Diff": "JSON 结构对比",
  "Bytes, Bitwise & IEEE-754": "字节、位运算与 IEEE-754",
  "Animated GIF Maker": "GIF 动图制作",
  "Markdown / Text to PDF": "Markdown 或文本转 PDF",
  "HTML / SVG to JSX": "HTML 或 SVG 转 JSX",
  "CSS Formatter": "CSS 格式化",
  "Unit Converter": "单位换算",
  "Math, Percentage & Loan Calculator": "数学、百分比与贷款计算器",
  "Slugifier & Mock Data Generator": "网址短名与模拟数据生成",
  "Image Converter": "图片转换",
  "Images to PDF": "图片转 PDF",
  "PDF Inspector": "PDF 检查",
  "SVG Optimizer": "SVG 优化",
  "ASCII Banner": "ASCII 字符画",
  "String Escaper": "字符串转义",
  "Pin Image": "图片置顶",
  "Data Converter": "数据转换",
  "XML Formatter & Validator": "XML 格式化与校验",
  ".env Diff & Redactor": ".env 对比与脱敏",
  "JSON to Types": "JSON 转类型定义",
  "World Clock & Date Diff": "世界时钟与日期差",
  "SQL Formatter": "SQL 格式化",
  ".gitignore Generator": ".gitignore 生成",
  "Nginx Config Generator": "Nginx 配置生成",
  "Template Expander": "模板展开",
  "Markdown Preview": "Markdown 预览",
  "Text & Number Bases": "文本与进制转换",
  "Password / IDs": "密码与标识符",
  "Text diff": "文本对比",
  "Hash verify": "哈希校验",
  "Entity Extractor": "实体提取",
  "User-Agent Parser": "User-Agent 解析",
  Recipe: "处理流程",
  "XOR & crib": "异或与已知明文",
  "Binary inspector": "二进制检查",
  "Log analysis": "日志分析",
  "CTF forensics": "CTF 取证",
  "Hex Viewer & Binary Diff": "十六进制查看与二进制对比",
  "Classic Encodings": "经典编码",
  "HTTP Header Grader": "HTTP 响应头评分",
  "TLS Inspector": "TLS 检查",
  "HMAC Studio": "HMAC 工作室",
  "Regex Tester": "正则表达式测试",
  "Regex ReDoS": "正则表达式拒绝服务风险",
  "Archive audit": "压缩包审计",
  "Ignore drift": "忽略规则差异",
  "expected three JWT segments": "JWT 应包含三段内容",
  "invalid JWT payload base64url": "JWT 载荷的 Base64URL 编码无效",
  "invalid JWT header base64url": "JWT 头部的 Base64URL 编码无效",
  "invalid JWT signature base64url": "JWT 签名的 Base64URL 编码无效",
  "JWT payload is not UTF-8": "JWT 载荷不是有效的 UTF-8 文本",
  "expected curl and a URL": "请输入包含网址的 curl 命令",
  "expected HTTP or HTTPS URL": "请输入 HTTP 或 HTTPS 网址",
  "invalid HTTP header": "HTTP 请求头无效",
  "expected one unencrypted RSA, ECDSA or Ed25519 PEM key":
    "请输入一个未加密的 RSA、ECDSA 或 Ed25519 PEM 密钥",
  "expected PEM certificates or certificate requests":
    "请输入 PEM 格式的证书或证书签名请求",
  "invalid certificate": "证书无效",
  "expected encoded protobuf bytes up to 1 MiB":
    "请输入编码后的 Protobuf 数据，解码后不得超过 1 MiB",
  "truncated protobuf varint": "Protobuf 变长整数不完整",
  "Enter 1 to 50 non-empty lines": "请输入 1 到 50 行非空内容",
  " complete": " 已完成",
};
export const t = (key) =>
  document.documentElement.lang === "zh-CN" && Object.hasOwn(zh, key)
    ? zh[key]
    : key;

// Capture only static template labels before any user or API data is inserted.
export function bindLabels(root, signal) {
  const labels = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    const original = node.data,
      key = original.trim();
    if (Object.hasOwn(zh, key))
      labels.push(() => (node.data = original.replace(key, t(key))));
  }
  for (const el of root.querySelectorAll(
    "[aria-label],[title],[placeholder]",
  )) {
    for (const attr of ["aria-label", "title", "placeholder"]) {
      const key = el.getAttribute(attr);
      if (key && Object.hasOwn(zh, key))
        labels.push(() => el.setAttribute(attr, t(key)));
    }
  }
  const update = () => labels.forEach((apply) => apply());
  update();
  document.addEventListener("languagechange", update, { signal });
}
