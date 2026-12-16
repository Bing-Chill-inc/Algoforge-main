import path from "path";
import fs from "fs";

/** Canaux partagés avec `front-editeur/src/runtime/electronHost.ts`. */
export const SAVE_FILE_CHANNEL = "algoforge:save-file";
export const SAVE_BEFORE_CLOSE_GLOBAL = "algoforgeSaveBeforeClose";

export const CLOSE_CHOICES = Object.freeze({
	SAVE: 0,
	DISCARD: 1,
	CANCEL: 2,
});

let quitRequested = false;
let lastSaveDirectory = null;

/**
 * Handlers de niveau application : enregistrement natif des .af et suivi
 * d'une demande de fermeture de l'application (Cmd+Q, menu Quitter…).
 */
export function registerUnsavedChangesHandlers({ app, dialog, ipcMain, BrowserWindow }) {
	app.on("before-quit", () => {
		quitRequested = true;
	});

	ipcMain.handle(SAVE_FILE_CHANNEL, (event, request) =>
		saveFileWithDialog({
			app,
			dialog,
			window: BrowserWindow.fromWebContents(event.sender),
			request,
		}),
	);
}

export async function saveFileWithDialog({ app, dialog, window, request, writeFile = fs.promises.writeFile }) {
	const { suggestedName, content } = request ?? {};
	if (typeof content !== "string") return false;

	const fileName = sanitizeFileName(suggestedName);
	const { canceled, filePath } = await dialog.showSaveDialog(window, {
		defaultPath: path.join(lastSaveDirectory ?? app.getPath("documents"), fileName),
		filters: [{ name: "AlgoForge", extensions: ["af"] }],
	});
	if (canceled || !filePath) return false;

	try {
		await writeFile(filePath, content, "utf8");
	} catch (error) {
		dialog.showErrorBox(
			"Enregistrement impossible",
			error instanceof Error ? error.message : String(error),
		);
		return false;
	}
	lastSaveDirectory = path.dirname(filePath);
	return true;
}

export function sanitizeFileName(name) {
	const base = typeof name === "string" ? path.basename(name.trim()) : "";
	const withoutForbidden = base.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_");
	if (!withoutForbidden || withoutForbidden === ".af") return "Algorithme.af";
	return withoutForbidden.toLowerCase().endsWith(".af")
		? withoutForbidden
		: `${withoutForbidden}.af`;
}

/**
 * Quand la page refuse la fermeture (`beforeunload` annulé car le document a
 * des modifications non enregistrées), propose Enregistrer / Ne pas enregistrer / Annuler.
 *
 * La boîte de dialogue est asynchrone : le refus de la page s'applique toujours,
 * puis la fenêtre est refermée explicitement si l'utilisateur le décide.
 */
export function guardUnsavedChanges(editorWindow, { app, dialog }) {
	const contents = editorWindow.webContents;
	let allowClose = false;
	let busy = false;

	const closeWindow = () => {
		allowClose = true;
		editorWindow.close();
	};

	contents.on("will-prevent-unload", async (event) => {
		if (allowClose) {
			event.preventDefault();
			return;
		}
		// Une relance de app.quit() peut redemander la fermeture pendant que la
		// boîte de dialogue ou la sauvegarde est en cours : on la laisse refusée.
		if (busy) return;
		busy = true;

		try {
			const { response } = await dialog.showMessageBox(editorWindow, {
				type: "warning",
				buttons: ["Enregistrer", "Ne pas enregistrer", "Annuler"],
				defaultId: CLOSE_CHOICES.SAVE,
				cancelId: CLOSE_CHOICES.CANCEL,
				noLink: true,
				message: "Voulez-vous enregistrer les modifications apportées à cet algorithme ?",
				detail: "Si vous n'enregistrez pas, vos modifications seront perdues.",
			});

			if (response === CLOSE_CHOICES.DISCARD) return closeWindow();
			if (response === CLOSE_CHOICES.SAVE) {
				const saved = await contents
					.executeJavaScript(`globalThis.${SAVE_BEFORE_CLOSE_GLOBAL}?.() ?? false`, true)
					.catch((error) => {
						console.error("Enregistrement avant fermeture impossible", error);
						return false;
					});
				if (saved === true) return closeWindow();
			}
			// Annulé (ou sauvegarde abandonnée) : la fenêtre reste ouverte et
			// l'application ne doit plus chercher à quitter.
			quitRequested = false;
		} finally {
			busy = false;
		}
	});

	// Le refus de la page a interrompu app.quit() : on le relance une fois
	// cette fenêtre fermée pour traiter les fenêtres suivantes.
	editorWindow.on("closed", () => {
		if (allowClose && quitRequested) app.quit();
	});
}
