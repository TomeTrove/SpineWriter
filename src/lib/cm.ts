// The only module that imports CodeMirror. It is loaded with a dynamic import()
// the first time a text file is opened, so it stays out of the startup bundle.
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { oneDark } from "@codemirror/theme-one-dark";
import type { Kind } from "./api";

export type OnEdit = (state: EditorState) => void;

// Each language pack is its own dynamic import, so it becomes a separate chunk.
async function languageFor(kind: Kind): Promise<Extension[]> {
  switch (kind) {
    case "html":
      return [(await import("@codemirror/lang-html")).html()];
    case "css":
      return [(await import("@codemirror/lang-css")).css()];
    case "xml":
      return [(await import("@codemirror/lang-xml")).xml()];
    default:
      return [];
  }
}

/** Builds an editor state for one file. `onEdit` runs on every document change. */
export async function makeState(
  kind: Kind,
  doc: string,
  onEdit: OnEdit,
  readOnly = false,
): Promise<EditorState> {
  const language = await languageFor(kind);
  return EditorState.create({
    doc,
    extensions: [
      lineNumbers(),
      highlightActiveLine(),
      history(),
      keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
      oneDark,
      EditorView.lineWrapping,
      EditorState.readOnly.of(readOnly),
      ...language,
      EditorView.updateListener.of((update) => {
        if (update.docChanged) onEdit(update.state);
      }),
    ],
  });
}

export function createView(parent: HTMLElement): EditorView {
  return new EditorView({ parent });
}
