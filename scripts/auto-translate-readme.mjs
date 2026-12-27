import fs from "node:fs";
import path from "node:path";

const apiKey = process.env.GEMINI_API_KEY;
if (!apiKey) {
  console.log("Khong tim thay GEMINI_API_KEY, bo qua buoc dich README.");
  process.exit(0);
}

const sourcePath = path.resolve("README.md");
const targetPath = path.resolve("README.vi.md");

if (!fs.existsSync(sourcePath)) {
  console.log("Khong tim thay README.md, bo qua.");
  process.exit(0);
}

const sourceText = fs.readFileSync(sourcePath, "utf8");

// Neu file README.md hien tai da la ban tieng Viet co dau danh dau thi khong dich lai
const marker = "<!-- MuelleVN-auto-vi -->";
if (sourceText.includes(marker)) {
  console.log("README.md da o ban tieng Viet, khong can dich lai.");
  process.exit(0);
}

const model = "gemini-3.5-flash-lite";
const url = `https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent?key=${apiKey}`;

const prompt = `Bạn là biên dịch viên kỹ thuật. Hãy dịch toàn bộ nội dung file README Markdown dưới đây từ tiếng Anh sang tiếng Việt tự nhiên, ngắn gọn, dễ hiểu.

QUY TẮC BẮT BUỘC:
1. Giữ nguyên 100% cấu trúc Markdown, thẻ HTML, class, thuộc tính, URL, đường dẫn ảnh, liên kết, tên thương hiệu (Muelle, Windows, macOS, Linux, GitHub, Tauri...) và các khối code.
2. Không thêm lời giải thích, không bọc toàn bộ kết quả trong dấu \`\`\`markdown.
3. Ở dòng chuyển ngôn ngữ (ví dụ: English · Español · ...), thêm **Tiếng Việt** lên đầu dòng.

Nội dung cần dịch:
${sourceText}`;

async function main() {
  const res = await fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      contents: [{ parts: [{ text: prompt }] }],
      generationConfig: { temperature: 0.2 },
    }),
  });

  if (!res.ok) {
    const errText = await res.text();
    throw new Error(`Gemini API error ${res.status}: ${errText}`);
  }

  const data = await res.json();
  const translated =
    data?.candidates?.[0]?.content?.parts?.[0]?.text?.trim() || "";

  if (!translated) {
    throw new Error("Gemini API tra ve noi dung rong.");
  }

  const output = `${marker}\n${translated}\n`;
  fs.writeFileSync(targetPath, output, "utf8");
  console.log("Da dich va luu thanh cong vao README.vi.md");
}

main().catch((err) => {
  console.error("Loi dich README:", err.message);
  process.exit(1);
});
