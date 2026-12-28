export type Block = { kind: "heading" | "text"; text: string } | { kind: "list"; items: string[] };

/** A short line in capitals acts as a heading in store texts. */
function isHeading(line: string): boolean {
  const letters = line.match(/\p{L}/gu)?.length ?? 0;
  // Japanese and Arabic have no capitals: nothing there looks like a heading.
  return letters >= 3 && line.length <= 90 && line === line.toUpperCase() && line !== line.toLowerCase();
}

/** Raw store text: paragraphs separated by an empty line, bullets as “•”. */
export function readStory(raw: string): Block[] {
  const blocks: Block[] = [];
  for (const paragraph of raw.split(/\n\s*\n/)) {
    let joined = false;
    for (const line of paragraph.split("\n").map((l) => l.trim()).filter(Boolean)) {
      const last = blocks.at(-1);
      const item = /^[•▪◦‣–*-]\s+(.+)$/.exec(line)?.[1];
      if (item) {
        if (last?.kind === "list") last.items.push(item);
        else blocks.push({ kind: "list", items: [item] });
        joined = false;
      } else if (isHeading(line)) {
        blocks.push({ kind: "heading", text: line });
        joined = false;
      } else if (joined && last?.kind === "text") last.text += `\n${line}`;
      else {
        blocks.push({ kind: "text", text: line });
        joined = true;
      }
    }
  }
  return blocks;
}
