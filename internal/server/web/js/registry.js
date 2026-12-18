export const workspaces = [
  {
    id: "home",
    label: "Home",
    icon: "Overview",
    tools: [
      {
        id: "overview",
        label: "Overview",
      },
    ],
  },
  {
    id: "system",
    label: "System",
    icon: "host",
    tools: [
      {
        id: "memory",
        label: "Memory",
      },
      {
        id: "network",
        label: "Network",
      },
      {
        id: "disk-usage",
        label: "Disk usage",
      },
      {
        id: "duplicates",
        label: "Duplicates",
      },
      { id: "rename", label: "PowerRename" },
      { id: "cidr", label: "CIDR" },
      { id: "chmod", label: "Chmod" },
    ],
  },
  {
    id: "vault",
    label: "Vault",
    icon: "Security",
    tools: [],
  },
  {
    id: "links",
    label: "Links",
    icon: "links",
    tools: [
      { id: "clean", label: "Clean & Parse" },
      { id: "inspect", label: "Inspect & QR" },
      { id: "media", label: "Media Fetcher" },
    ],
  },
  {
    id: "studio",
    label: "Studio",
    icon: "Dev",
    tools: [
      { id: "qr", label: "QR Studio" },
      { id: "json-query", label: "JSONPath Query" },
      { id: "json-diff", label: "Structural JSON Diff" },
      { id: "calc", label: "Bytes, Bitwise & IEEE-754" },
      { id: "image", label: "Image Converter" },
      { id: "pdf", label: "Images to PDF" },
      { id: "pin", label: "Pin Image" },
      { id: "data", label: "Data Converter" },
      { id: "curl", label: "cURL to Code" },
      { id: "sql", label: "SQL Formatter" },
      { id: "markdown", label: "Markdown Preview" },
      { id: "text", label: "Text & Number Bases" },
      { id: "color", label: "Color & Contrast" },
      { id: "cron", label: "Cron" },
      { id: "secrets", label: "Password / IDs" },
      {
        id: "jwt",
        label: "JWT",
      },
      {
        id: "json",
        label: "JSON",
      },
      {
        id: "text-diff",
        label: "Text diff",
      },
      {
        id: "timestamp",
        label: "Timestamp",
      },
      {
        id: "hash-verify",
        label: "Hash verify",
      },
    ],
  },
  {
    id: "analyze",
    label: "Analyze",
    icon: "analyze",
    tools: [
      {
        id: "recipe",
        label: "Recipe",
      },
      {
        id: "auto-decode",
        label: "Auto decode",
      },
      {
        id: "xor-crib",
        label: "XOR & crib",
      },
      {
        id: "binary-inspector",
        label: "Binary inspector",
      },
      {
        id: "log-analysis",
        label: "Log analysis",
      },
      {
        id: "ctf-forensics",
        label: "CTF forensics",
      },
      {
        id: "x509",
        label: "X.509 Certificate & CSR",
      },
      { id: "http-headers", label: "HTTP Header Grader" },
      { id: "keygen", label: "Keypair Generator" },
      { id: "hmac", label: "HMAC Studio" },
      { id: "regex-test", label: "Regex Tester" },
      {
        id: "regex-redos",
        label: "Regex ReDoS",
      },
      {
        id: "archive-audit",
        label: "Archive audit",
      },
      {
        id: "ignore-drift",
        label: "Ignore drift",
      },
    ],
  },
  {
    id: "share",
    label: "Share",
    icon: "share",
    tools: [{ id: "lan", label: "LAN Share" }],
  },
];
