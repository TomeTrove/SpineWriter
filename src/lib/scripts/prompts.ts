// Checks the arguments a script sends for ctx.prompt, ctx.confirm and ctx.choose before any dialog
// uses them. The script is not trusted with the dialog: text is turned into text and capped, and
// anything else is dropped. No imports, so Node can test this file.

const MAX_MESSAGE = 1000;
const MAX_TITLE = 100;
const MAX_LABEL = 40;
const MAX_CHOICES = 200;

type Options = Record<string, unknown>;

const asOptions = (value: unknown): Options => (typeof value === "object" && value !== null ? (value as Options) : {});

/** Text from a script: a string, capped in length. Anything else is the fallback. */
function text(value: unknown, max: number, fallback = ""): string {
  return typeof value === "string" ? value.slice(0, max) : fallback;
}

export interface PromptArgs {
  message: string;
  title: string;
  value: string;
  okLabel: string;
}

/** The dialog for ctx.prompt. The title defaults to the script's file name. */
export function promptArgs(message: unknown, options: unknown, fileName: string): PromptArgs {
  const o = asOptions(options);
  return {
    message: text(message, MAX_MESSAGE),
    title: text(o.title, MAX_TITLE) || fileName,
    value: text(o.default, MAX_MESSAGE),
    okLabel: text(o.okLabel, MAX_LABEL) || "OK",
  };
}

/** The dialog for ctx.confirm. */
export function confirmArgs(message: unknown, options: unknown, fileName: string): Omit<PromptArgs, "value"> {
  const o = asOptions(options);
  return {
    message: text(message, MAX_MESSAGE),
    title: text(o.title, MAX_TITLE) || fileName,
    okLabel: text(o.okLabel, MAX_LABEL) || "OK",
  };
}

export interface Choice {
  value: string;
  label: string;
}

/**
 * The choices for ctx.choose. A string is both value and label; an object gives its value and
 * label (the label defaults to the value). Blanks and repeats are dropped. There must be at least
 * one choice, and no more than the cap.
 */
export function chooseChoices(choices: unknown): Choice[] {
  if (!Array.isArray(choices)) throw new Error("choose() needs a list of choices.");
  const seen = new Set<string>();
  const out: Choice[] = [];
  for (const item of choices.slice(0, MAX_CHOICES * 2)) {
    let value: string;
    let label: string;
    if (typeof item === "string") {
      value = item.slice(0, MAX_MESSAGE);
      label = value;
    } else if (typeof item === "object" && item !== null && typeof (item as Options).value === "string") {
      value = ((item as Options).value as string).slice(0, MAX_MESSAGE);
      label = text((item as Options).label, MAX_MESSAGE, value);
    } else {
      continue;
    }
    if (value === "" || seen.has(value)) continue;
    seen.add(value);
    out.push({ value, label });
    if (out.length === MAX_CHOICES) break;
  }
  if (out.length === 0) throw new Error("choose() needs at least one choice.");
  return out;
}

/** The choice to start on: the script's `default` when it is one of the choices, else the first. */
export function chooseDefault(options: unknown, choices: Choice[]): string {
  const wanted = asOptions(options).default;
  const match = choices.find((c) => c.value === wanted);
  return match ? match.value : choices[0].value;
}

/** The dialog for ctx.choose: its message, title, OK label, and where it starts. */
export function chooseArgs(
  message: unknown,
  choices: unknown,
  options: unknown,
  fileName: string,
): { message: string; title: string; okLabel: string; choices: Choice[]; value: string } {
  const list = chooseChoices(choices);
  const o = asOptions(options);
  return {
    message: text(message, MAX_MESSAGE),
    title: text(o.title, MAX_TITLE) || fileName,
    okLabel: text(o.okLabel, MAX_LABEL) || "OK",
    choices: list,
    value: chooseDefault(options, list),
  };
}
