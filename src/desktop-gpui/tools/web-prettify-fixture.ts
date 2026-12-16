// Regenerates tests/fixtures/web_prettify.json: runs the web editor's own
// `reorganiserDispositionAlgoV2` (lifted out of Editeur.ts by method name) on every
// library algorithm, with reference sizes, and records the resulting positions.
//   bun tools/web-prettify-fixture.ts
import { readFileSync, readdirSync, existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const here = import.meta.dir;
const editeur = readFileSync(join(here, "../../front-editeur/src/PartieEditeur/Editeur.ts"), "utf8");
const lines = editeur.split("\n");

function method(name: string): string {
	const start = lines.findIndex((l) => l.startsWith(`\t${name}(`));
	if (start < 0) throw new Error(`method ${name} not found in Editeur.ts`);
	const end = lines.findIndex((l, i) => i > start && l === "\t}");
	return lines.slice(start, end + 1).join("\n");
}

const names = lines
	.map((l) => /^\t([A-Za-z]+V2)\(/.exec(l)?.[1])
	.filter((n): n is string => !!n)
	.concat([
		"obtenirHauteurReferenceNoeudMiseEnPage",
		"obtenirLargeurReferenceNoeudMiseEnPage",
		"obtenirLargeurElementEnVw",
		"obtenirHauteurElementEnVw",
		"listeProblemeEstVide",
		"texteProblemeEstVide",
		"nettoyerTexteImporte",
	]);
(globalThis as any).HTMLElement = class {};
const Layout = new Function(`return class {\n${[...new Set(names)].map(method).join("\n")}\n}`)();
const layout = new Layout();

const root = join(here, "../../front-editeur/src/Bibliotheque");
const result: Record<string, number[][]> = {};
for (const category of readdirSync(root).sort()) {
	if (!existsSync(join(root, category)) || category.includes(".")) continue;
	for (const entry of readdirSync(join(root, category)).sort()) {
		const file = join(root, category, entry, "algo.json");
		if (!existsSync(file)) continue;
		const json = JSON.parse(readFileSync(file, "utf8"));
		const algo = Array.isArray(json) ? json : json.algorithm;
		layout.reorganiserDispositionAlgoV2(algo);
		const positions: number[][] = [];
		const walk = (n: any) => {
			positions.push([parseFloat(n.abscisse), parseFloat(n.ordonnee)]);
			(n.enfants ?? []).forEach(walk);
			(n.conditions ?? []).forEach((c: any) => (c.enfants ?? []).forEach(walk));
		};
		algo.filter((n: any) => n.typeElement !== "DictionnaireDonnee").forEach(walk);
		result[`${category}/${entry}`] = positions;
	}
}
writeFileSync(join(here, "../tests/fixtures/web_prettify.json"), JSON.stringify(result, null, 1) + "\n");
console.log(`${Object.keys(result).length} algorithms written`);
