import fs from "node:fs";

const enPath = "apps/settings/src/i18n/en.json";
const viPath = "apps/settings/src/i18n/vi.json";
const en = JSON.parse(fs.readFileSync(enPath, "utf8"));
const vi = JSON.parse(fs.readFileSync(viPath, "utf8"));

const missing = {};
for (const [k, v] of Object.entries(en)) {
  if (!(k in vi)) missing[k] = v;
}

if (Object.keys(missing).length === 0) {
  console.log("vi.json da du khoa, khong can dich them.");
  process.exit(0);
}

const apiKey = process.env.GEMINI_API_KEY;
if (!apiKey) {
  console.log("Thieu GEMINI_API_KEY, giu tam gia tri tieng Anh cho khoa moi de khong loi build.");
  for (const [k, v] of Object.entries(missing)) vi[k] = v;
  fs.writeFileSync(viPath, JSON.stringify(vi, null, 2) + "\n");
  process.exit(0);
}

const prompt = `Dịch toàn bộ giá trị trong JSON sau sang tiếng Việt tự nhiên cho giao diện ứng dụng Windows/macOS. Giữ nguyên chính xác mọi key và biến trong ngoặc nhọn như {app}, {name}, {version}, {count}, {query}, {shortcut}. Chỉ trả về JSON hợp lệ:\n${JSON.stringify(missing, null, 2)}`;

const res = await fetch(
  `https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key=${apiKey}`,
  {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      contents: [{ parts: [{ text: prompt }] }],
      generationConfig: { responseMimeType: "application/json" },
    }),
  }
);

const data = await res.json();
const raw = data?.candidates?.[0]?.content?.parts?.[0]?.text ?? "{}";
const translated = JSON.parse(raw);

const merged = {};
for (const key of Object.keys(en)) {
  merged[key] = vi[key] ?? translated[key] ?? en[key];
}
fs.writeFileSync(viPath, JSON.stringify(merged, null, 2) + "\n");
console.log(`Da tu dong bo sung ${Object.keys(missing).length} khoa vao vi.json`);
