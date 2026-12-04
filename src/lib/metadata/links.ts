/** Whether text is a web address (http or https) that can be opened in the browser. */
export function isWebAddress(text: string): boolean {
  const value = text.trim();
  if (value === "") return false;
  try {
    const url = new URL(value);
    return url.protocol === "http:" || url.protocol === "https:";
  } catch {
    return false;
  }
}
