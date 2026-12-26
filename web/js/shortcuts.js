import { icon, snack, t } from "./core.js";
import { workspaces } from "./registry.js";
const labels = new Map();
for (const w of workspaces) {
  if (w.id === "home") continue;
  if (!w.tools.length) labels.set(w.id, w.label);
  for (const t of w.tools) labels.set(w.id + "/" + t.id, t.label);
}
function ids(key) {
  try {
    const list = JSON.parse(localStorage.getItem(key));
    return [...new Set(list.filter((id) => labels.has(id)))];
  } catch {
    return [];
  }
}
function save(key, list) {
  localStorage.setItem(key, JSON.stringify(list));
}
export function shortcuts(workspace, tool, signal) {
  if (workspace.id === "home") {
    const bar = document.createElement("section");
    bar.className = "stack shortcuts";
    for (const key of ["favorites", "recent"]) {
      const row = document.createElement("div");
      row.className = "row";
      const label = document.createElement("strong");
      label.textContent = t(key === "favorites" ? "Favorites" : "Recent tools");
      row.append(label);
      for (const id of ids(key)) {
        const b = document.createElement("button");
        b.className = "chip";
        b.textContent = t(labels.get(id));
        b.onclick = () => (location.hash = "/" + id);
        row.append(b);
      }
      if (row.childElementCount === 1) {
        if (key === "recent") continue;
        const hint = document.createElement("small");
        hint.textContent = t("Select the star beside a tool to pin it here.");
        row.append(hint);
      }
      bar.append(row);
    }
    document.querySelector("#view").before(bar);
    document.addEventListener(
      "languagechange",
      () => {
        bar.remove();
        shortcuts(workspace, tool, signal);
      },
      { signal, once: true },
    );
    return;
  }
  const id = workspace.id + (tool ? "/" + tool.id : "");
  save("recent", [id, ...ids("recent").filter((x) => x !== id)].slice(0, 6));
  const star = document.createElement("button");
  star.id = "favorite";
  star.className = "icon";
  function update() {
    const active = ids("favorites").includes(id);
    star.title = t(active ? "Unfavorite " : "Favorite ") + t(labels.get(id));
    star.setAttribute("aria-label", star.title);
    star.setAttribute("aria-pressed", active);
    star.innerHTML = `<svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path fill="${active ? "currentColor" : "none"}" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" d="M12 3l2.8 5.9 6.5.9-4.7 4.6 1.1 6.5-5.7-3-5.7 3 1.1-6.5-4.7-4.6 6.5-.9Z"/></svg>`;
  }
  star.onclick = () => {
    const list = ids("favorites");
    save(
      "favorites",
      list.includes(id) ? list.filter((x) => x !== id) : [id, ...list],
    );
    snack(t(list.includes(id) ? "Unpinned " : "Pinned ") + t(labels.get(id)));
    update();
  };
  update();
  document.addEventListener("languagechange", update, { signal });
  const title = document.querySelector("h1");
  const row = document.createElement("div");
  row.className = "row";
  title.before(row);
  row.append(title, star);
}

const aliases = {
  home: "主页 首页",
  system: "系统",
  links: "链接 网址",
  studio: "工作室 开发",
  analyze: "分析",
  share: "共享 分享",
  overview: "ports host 端口 概览 主机",
  memory: "RAM auto-clean 内存 清理",
  network: "latency probe ping 网络 延迟",
  "disk-usage": "磁盘 空间",
  duplicates: "重复文件 去重",
  rename: "批量重命名",
  cidr: "子网",
  dns: "域名解析",
  mac: "物理地址",
  chmod: "权限",
  search: "文件搜索",
  manifest: "校验清单",
  "ip-convert": "地址转换",
  "http-client": "请求 接口测试",
  vault:
    "2FA OTP TOTP HOTP Steam Authenticator notes 保险库 密码库 双因素 二步验证 两步验证 验证码 动态口令 密钥 笔记",
  clean: "URL 清理链接 去追踪",
  inspect: "URL 检查链接 二维码检查",
  media: "ffmpeg 视频 下载 转码",
  lan: "局域网 局域网共享 文件传输 文件分享",
  qr: "qrcode 二维码 二维码生成",
  "csv-explore": "表格 筛选",
  palette: "取色 调色板",
  favicon: "图标",
  "json-schema": "模式 校验",
  "json-query": "查询",
  "json-diff": "结构对比",
  calc: "位运算 字节",
  gif: "动图",
  "text-pdf": "文本转PDF 文档",
  jsx: "组件转换",
  css: "样式 格式化",
  units: "单位换算",
  math: "计算器 贷款",
  mock: "模拟数据",
  image: "图片转换 图像",
  pdf: "图片转PDF 合并",
  "pdf-inspect": "PDF检查 文档检查",
  svg: "矢量 优化",
  ascii: "字符画",
  escape: "转义",
  pin: "图片置顶",
  data: "yaml toml 数据转换",
  xml: "格式化 验证",
  "env-diff": "环境变量 脱敏",
  "docker-compose": "容器",
  "json-types": "类型生成",
  timezones: "时区 世界时钟 日期差",
  curl: "代码生成",
  sql: "格式化 数据库",
  gitignore: "忽略文件",
  nginx: "配置生成",
  template: "模板",
  markdown: "预览",
  text: "进制 文本",
  color: "颜色 对比度",
  cron: "定时任务",
  secrets: "uuid 密码生成",
  jwt: "token 令牌 签名 验签",
  json: "format pretty minify 格式化 压缩 JSON格式化",
  "text-diff": "文本对比",
  timestamp: "unix epoch 时间戳",
  "hash-verify": "哈希 校验",
  entities: "实体提取",
  ua: "浏览器标识",
  recipe: "配方",
  "auto-decode": "base64 自动解码",
  "xor-crib": "异或",
  "binary-inspector": "二进制检查",
  "log-analysis": "日志",
  "ctf-forensics": "夺旗 取证",
  x509: "证书",
  hex: "十六进制",
  protobuf: "协议 解码",
  "key-inspect": "密钥检查",
  certgen: "证书生成",
  classic: "经典编码",
  "http-headers": "响应头",
  tls: "连接检查",
  keygen: "密钥生成",
  hmac: "消息认证",
  "regex-test": "正则表达式",
  "regex-redos": "正则性能",
  "archive-audit": "压缩包审计",
  "ignore-drift": "忽略规则",
};

const commands = workspaces.flatMap((w) =>
  (w.tools.length ? w.tools : [null]).map((t) => ({
    id: w.id + (t ? "/" + t.id : ""),
    workspace: w.label,
    tool: t?.label,
    icon: w.icon,
    fields: [
      t?.label,
      t?.id,
      w.label,
      ...(aliases[w.id]?.split(" ") || []),
      ...(aliases[t?.id]?.split(" ") || []),
    ]
      .filter(Boolean)
      .map((s) => s.toLowerCase()),
  })),
);

// Exact names and aliases precede prefixes, substrings, then ordered letters.
function score(fields, term) {
  let best = Infinity;
  for (const field of fields) {
    if (field === term) return 0;
    if (field.startsWith(term)) best = Math.min(best, 1);
    else if (field.includes(term)) best = Math.min(best, 2);
    else if (best > 2) {
      let end = 0;
      for (const ch of term) {
        end = field.indexOf(ch, end) + 1;
        if (!end) break;
      }
      if (end)
        best = Math.min(best, 3 + end - term.length + field.length / 100);
    }
  }
  return best;
}

export function setupCommands() {
  const palette = document.querySelector("#palette"),
    input = palette.querySelector("input"),
    list = palette.querySelector("section"),
    help = document.querySelector("#keys");
  let selected;
  function select(index) {
    const items = list.children;
    items[selected]?.setAttribute("aria-selected", "false");
    input.removeAttribute("aria-activedescendant");
    if (!items.length) return;
    selected = (index + items.length) % items.length;
    const item = items[selected];
    item.setAttribute("aria-selected", "true");
    input.setAttribute("aria-activedescendant", item.id);
    item.scrollIntoView({ block: "nearest" });
  }
  function filter() {
    const terms = input.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const recent = terms.length ? [] : ids("recent");
    const matches = commands
      .map((command) => {
        const rank = recent.indexOf(command.id);
        const weight = terms.reduce(
          (sum, term) =>
            sum +
            score(
              [
                ...command.fields,
                t(command.workspace).toLowerCase(),
                t(command.tool || "").toLowerCase(),
              ],
              term,
            ),
          0,
        );
        return {
          command,
          rank,
          weight: rank < 0 ? weight : rank - recent.length,
        };
      })
      .filter((m) => Number.isFinite(m.weight))
      .sort((a, b) => a.weight - b.weight);
    list.replaceChildren();
    for (const { command, rank } of matches) {
      const b = document.createElement("button");
      b.id = "command-" + list.childElementCount;
      b.tabIndex = -1;
      b.setAttribute("role", "option");
      b.innerHTML = icon(command.icon);
      b.append(
        t(command.workspace) + (command.tool ? " · " + t(command.tool) : ""),
      );
      if (rank >= 0)
        b.insertAdjacentHTML("beforeend", `<small>${t("Recent")}</small>`);
      b.onclick = () => {
        palette.close();
        location.hash = "/" + command.id;
      };
      list.append(b);
    }
    document.querySelector("#matches").textContent = matches.length
      ? matches.length + t(" results · ↑ ↓ to select · Enter to open")
      : t("No matching tools");
    list.scrollTop = 0;
    select(0);
  }
  function open(query = "") {
    input.value = query;
    palette.showModal();
    input.focus();
    filter();
  }
  document.querySelector("#search").onclick = () => open();
  document.querySelector("#help").onclick = () => help.showModal();
  help.querySelector("button").onclick = () => help.close();
  input.oninput = filter;
  document.addEventListener("keydown", (e) => {
    if (e.isComposing || e.defaultPrevented || e.altKey) return;
    const mod = e.ctrlKey || e.metaKey;
    if (palette.open) {
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        input.select();
      } else if (["ArrowUp", "ArrowDown", "Enter"].includes(e.key)) {
        e.preventDefault();
        if (e.key === "Enter") list.children[selected]?.click();
        else select(selected + (e.key === "ArrowUp" ? -1 : 1));
      }
      return;
    }
    if (document.querySelector("dialog[open]")) return;
    if (mod && e.key === "Enter") {
      const scope = e.target.closest("#view form, .link-hub article, .smart");
      const action = scope?.querySelector("button.primary");
      if (action) {
        e.preventDefault();
        if (!e.repeat && !action.disabled) action.click();
      }
      return;
    }
    const plain =
      !mod &&
      !e.target.isContentEditable &&
      !e.target.closest("input,textarea,select");
    if ((mod && e.key.toLowerCase() === "k") || (plain && e.key === "/")) {
      e.preventDefault();
      open();
    } else if (plain && e.key === "?") {
      e.preventDefault();
      help.showModal();
    }
  });
  return open;
}
