// The only module that imports CodeMirror. It is loaded with a dynamic import()
// the first time a text file is opened, so it stays out of the startup bundle.
import { EditorState, StateEffect, StateField, type Extension } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  keymap,
  lineNumbers,
  highlightActiveLine,
  type DecorationSet,
  type KeyBinding,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { oneDark } from "@codemirror/theme-one-dark";
import type { Kind } from "./api";

export type OnEdit = (state: EditorState) => void;

/** Highlights a range (the match the Find panel shows), or clears the highlight with null. */
export const setFound = StateEffect.define<{ from: number; to: number } | null>();

const foundMark = Decoration.mark({ class: "cm-found" });

/** The highlight. Any change to the text clears it, since its positions no longer mean anything. */
const foundField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    let next = tr.docChanged ? Decoration.none : value;
    for (const effect of tr.effects) {
      if (effect.is(setFound)) {
        next = effect.value ? Decoration.set([foundMark.range(effect.value.from, effect.value.to)]) : Decoration.none;
      }
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

const foundTheme = EditorView.baseTheme({ ".cm-found": { backgroundColor: "#613214", borderRadius: "2px" } });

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

/** The parts every editor has: numbering, history, keys, colours, line wrapping and the change listener. */
function baseExtensions(
  onEdit: OnEdit,
  readOnly: boolean,
  language: Extension[],
  extraKeys: KeyBinding[],
): Extension[] {
  return [
    lineNumbers(),
    highlightActiveLine(),
    history(),
    keymap.of([...extraKeys, ...defaultKeymap, ...historyKeymap, indentWithTab]),
    oneDark,
    foundField,
    foundTheme,
    EditorView.lineWrapping,
    EditorState.readOnly.of(readOnly),
    ...language,
    EditorView.updateListener.of((update) => {
      if (update.docChanged) onEdit(update.state);
    }),
  ];
}

/** Builds an editor state for one file. `onEdit` runs on every document change. */
export async function makeState(
  kind: Kind,
  doc: string,
  onEdit: OnEdit,
  readOnly = false,
): Promise<EditorState> {
  const language = await languageFor(kind);
  return EditorState.create({ doc, extensions: baseExtensions(onEdit, readOnly, language, []) });
}

/**
 * Builds an editor state for a TypeScript script, highlighted as TypeScript. `onSave` runs on
 * Ctrl+S (or Cmd+S); the key is handled here, so the book is not saved as well.
 */
export async function makeScriptState(doc: string, onEdit: OnEdit, onSave: () => void): Promise<EditorState> {
  const { javascript } = await import("@codemirror/lang-javascript");
  const saveKey: KeyBinding = {
    key: "Mod-s",
    preventDefault: true,
    run: () => {
      onSave();
      return true;
    },
  };
  return EditorState.create({
    doc,
    extensions: baseExtensions(onEdit, false, [javascript({ typescript: true })], [saveKey]),
  });
}

/**
 * Creates an editor view. `onDocChange` runs after a transaction that changed the text (not when the
 * state is replaced with setState), so a component can tell its own edits from the rest.
 */
/** A scroll effect that puts the position in the vertical middle of the view. */
export const centerOn = (pos: number) => EditorView.scrollIntoView(pos, { y: "center" });

export function createView(parent: HTMLElement, onDocChange?: () => void): EditorView {
  return new EditorView({
    parent,
    dispatchTransactions(transactions, view) {
      view.update(transactions);
      if (onDocChange && transactions.some((tr) => tr.docChanged)) onDocChange();
    },
  });
}
