// Keep the array valid JSON for --list-tools.
export const workspaces = [
  {
    "id": "home",
    "label": "Home",
    "icon": "Overview",
    "tools": [
      { "id": "overview", "label": "Overview" }
    ]
  },
  {
    "id": "system",
    "label": "System",
    "icon": "host",
    "tools": [
      { "id": "memory", "label": "Memory" },
      { "id": "network", "label": "Network" },
      { "id": "disk-usage", "label": "Disk usage" },
      { "id": "duplicates", "label": "Duplicates" },
      { "id": "rename", "label": "PowerRename" },
      { "id": "cidr", "label": "CIDR" },
      { "id": "dns", "label": "DNS Inspector" },
      { "id": "mac", "label": "MAC Address, EUI-64 & OUI" },
      { "id": "chmod", "label": "Chmod" },
      { "id": "search", "label": "File Search" },
      { "id": "manifest", "label": "SHA256SUMS Manifest" },
      { "id": "ip-convert", "label": "IPv4/IPv6 Converter" },
      { "id": "http-client", "label": "HTTP API Tester" }
    ]
  },
  {
    "id": "vault",
    "label": "Vault",
    "icon": "Security",
    "tools": []
  },
  {
    "id": "links",
    "label": "Links",
    "icon": "links",
    "tools": [
      { "id": "clean", "label": "Clean & Parse" },
      { "id": "inspect", "label": "Inspect & QR" },
      { "id": "media", "label": "Media Fetcher" }
    ]
  },
  {
    "id": "studio",
    "label": "Studio",
    "icon": "Dev",
    "tools": [
      { "id": "qr", "label": "QR Studio" },
      { "id": "csv-explore", "label": "CSV / TSV Explorer" },
      { "id": "palette", "label": "Dominant Color Palette" },
      { "id": "favicon", "label": "Favicon ZIP & ICO" },
      { "id": "json-schema", "label": "JSON Schema" },
      { "id": "json-query", "label": "JSONPath Query" },
      { "id": "json-diff", "label": "Structural JSON Diff" },
      { "id": "calc", "label": "Bytes, Bitwise & IEEE-754" },
      { "id": "gif", "label": "Animated GIF Maker" },
      { "id": "text-pdf", "label": "Markdown / Text to PDF" },
      { "id": "jsx", "label": "HTML / SVG to JSX" },
      { "id": "css", "label": "CSS Formatter" },
      { "id": "units", "label": "Unit Converter" },
      { "id": "math", "label": "Math, Percentage & Loan Calculator" },
      { "id": "mock", "label": "Slugifier & Mock Data Generator" },
      { "id": "image", "label": "Image Converter" },
      { "id": "pdf", "label": "Images to PDF" },
      { "id": "pdf-inspect", "label": "PDF Inspector" },
      { "id": "svg", "label": "SVG Optimizer" },
      { "id": "ascii", "label": "ASCII Banner" },
      { "id": "escape", "label": "String Escaper" },
      { "id": "pin", "label": "Pin Image" },
      { "id": "data", "label": "Data Converter" },
      { "id": "xml", "label": "XML Formatter & Validator" },
      { "id": "env-diff", "label": ".env Diff & Redactor" },
      { "id": "docker-compose", "label": "Docker Run to Compose" },
      { "id": "json-types", "label": "JSON to Types" },
      { "id": "timezones", "label": "World Clock & Date Diff" },
      { "id": "curl", "label": "cURL to Code" },
      { "id": "sql", "label": "SQL Formatter" },
      { "id": "gitignore", "label": ".gitignore Generator" },
      { "id": "nginx", "label": "Nginx Config Generator" },
      { "id": "template", "label": "Template Expander" },
      { "id": "markdown", "label": "Markdown Preview" },
      { "id": "text", "label": "Text & Number Bases" },
      { "id": "color", "label": "Color & Contrast" },
      { "id": "cron", "label": "Cron" },
      { "id": "secrets", "label": "Password / IDs" },
      { "id": "jwt", "label": "JWT Sign & Verify" },
      { "id": "json", "label": "JSON" },
      { "id": "text-diff", "label": "Text diff" },
      { "id": "timestamp", "label": "Timestamp" },
      { "id": "hash-verify", "label": "Hash verify" }
    ]
  },
  {
    "id": "analyze",
    "label": "Analyze",
    "icon": "analyze",
    "tools": [
      { "id": "entities", "label": "Entity Extractor" },
      { "id": "ua", "label": "User-Agent Parser" },
      { "id": "recipe", "label": "Recipe" },
      { "id": "auto-decode", "label": "Auto decode" },
      { "id": "xor-crib", "label": "XOR & crib" },
      { "id": "binary-inspector", "label": "Binary inspector" },
      { "id": "log-analysis", "label": "Log analysis" },
      { "id": "ctf-forensics", "label": "CTF forensics" },
      { "id": "x509", "label": "X.509 Certificate & CSR" },
      { "id": "hex", "label": "Hex Viewer & Binary Diff" },
      { "id": "protobuf", "label": "Protobuf Wire Decoder" },
      { "id": "key-inspect", "label": "PEM Key Inspector & Cert Matcher" },
      { "id": "certgen", "label": "Dev Certificate & CSR Generator" },
      { "id": "classic", "label": "Classic Encodings" },
      { "id": "http-headers", "label": "HTTP Header Grader" },
      { "id": "tls", "label": "TLS Inspector" },
      { "id": "keygen", "label": "Keypair Generator" },
      { "id": "hmac", "label": "HMAC Studio" },
      { "id": "regex-test", "label": "Regex Tester" },
      { "id": "regex-redos", "label": "Regex ReDoS" },
      { "id": "archive-audit", "label": "Archive audit" },
      { "id": "ignore-drift", "label": "Ignore drift" }
    ]
  },
  {
    "id": "share",
    "label": "Share",
    "icon": "share",
    "tools": [
      { "id": "lan", "label": "LAN Share" }
    ]
  }
];
