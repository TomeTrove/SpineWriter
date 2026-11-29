// Starting content for new files.

function escapeXml(value: string): string {
  return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

/** A new chapter: an XHTML document, linked to a stylesheet when the book has one. */
export function chapterTemplate(title: string, stylesheet: string | null | undefined): string {
  const name = escapeXml(title);
  const link = stylesheet ? `\n    <link rel="stylesheet" type="text/css" href="${stylesheet}"/>` : "";
  return `<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head>
    <title>${name}</title>${link}
  </head>
  <body>
    <h1>${name}</h1>
    <p></p>
  </body>
</html>
`;
}
