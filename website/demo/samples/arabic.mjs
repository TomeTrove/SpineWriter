// الفانوس (The Lantern): a very short story in Arabic, read right to left.
import { buildEpub, esc } from "./lib/epub.mjs";

const TITLE = "الفانوس";
const PARAGRAPHS = [
  "كان في القرية فانوس قديم معلق على باب البيت.",
  "كل مساء كانت ليلى تشعله قبل أن تغيب الشمس.",
  "قال لها جدها: الفانوس لا يضيء لنفسه، بل ليرى الآخرون طريقهم.",
  "في إحدى الليالي انقطعت الكهرباء في القرية، وسار رجل غريب في الظلام.",
  "خرجت ليلى بالفانوس وأضاءت له الطريق حتى وصل إلى البيت الصحيح.",
  "شكرها الرجل وقال: الشكر لك يا ليلى، فقد أضأتِ الطريق.",
  "في الصباح رفعت ليلى الفانوس إلى مكانه، وعرفت أن النور يكبر عندما يشارك.",
];

export function buildArabic(cover) {
  const body = [`    <h1>${esc(TITLE)}</h1>`, ...PARAGRAPHS.map((p) => `    <p>${esc(p)}</p>`)].join("\n");
  return buildEpub({
    id: "urn:uuid:6d5c4b3a-2f1e-4d0c-9b8a-7f6e5d4c3b2a",
    title: TITLE,
    creator: "Ada Example",
    language: "ar",
    description: "A girl lights an old lantern and shows a stranger the way home.",
    direction: "rtl",
    modified: "2026-01-01T00:00:00Z",
    css: `body { font-family: Tahoma, Arial, sans-serif; line-height: 1.9; margin: 6%; }
h1 { text-align: center; font-size: 1.6em; margin: 2em 0 1em; }
p { margin: 0 0 0.9em; text-indent: 0; }
`,
    cover: { href: "images/cover.png", data: cover },
    pages: [
      { href: "cover.xhtml", title: "الغلاف", body: `    <div style="text-align:center"><img src="images/cover.png" alt="الفانوس، فانوس مضيء في الظلام" style="max-width:100%;max-height:100vh"/></div>` },
      { href: "text/story.xhtml", title: TITLE, body },
    ],
    contents: [{ title: TITLE, href: "text/story.xhtml" }],
  });
}
