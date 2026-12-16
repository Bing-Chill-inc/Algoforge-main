import { hostKind } from "./runtime";

/** Canaux IPC partagés avec `src/electron/electron-main.js`. */
export const ELECTRON_SAVE_FILE_CHANNEL = "algoforge:save-file";
export const ELECTRON_SAVE_BEFORE_CLOSE_GLOBAL = "algoforgeSaveBeforeClose";

type IpcRenderer = {
	invoke(channel: string, ...args: unknown[]): Promise<unknown>;
};

const globalWithElectron = globalThis as typeof globalThis & {
	require?: (id: string) => unknown;
	[ELECTRON_SAVE_BEFORE_CLOSE_GLOBAL]?: () => Promise<boolean>;
};

let ipcRenderer: IpcRenderer | null | undefined;

function getIpcRenderer(): IpcRenderer | null {
	if (ipcRenderer !== undefined) return ipcRenderer;
	ipcRenderer = null;
	if (hostKind !== "electron") return ipcRenderer;
	try {
		// `nodeIntegration` expose `require` dans la fenêtre Electron.
		// Il est lu au runtime pour que le bundler ne cherche pas à résoudre "electron".
		const electron = globalWithElectron.require?.("electron") as
			| { ipcRenderer?: IpcRenderer }
			| undefined;
		ipcRenderer = electron?.ipcRenderer ?? null;
	} catch (error) {
		console.error("Electron IPC indisponible", error);
	}
	return ipcRenderer;
}

export function isElectronHost(): boolean {
	return getIpcRenderer() !== null;
}

/**
 * Demande au processus principal d'enregistrer un fichier via une boîte de dialogue native.
 * Résout `true` seulement si le fichier a réellement été écrit.
 */
export async function saveElectronFile(
	suggestedName: string,
	content: string,
): Promise<boolean> {
	const ipc = getIpcRenderer();
	if (!ipc) return false;
	try {
		return (await ipc.invoke(ELECTRON_SAVE_FILE_CHANNEL, {
			suggestedName,
			content,
		})) === true;
	} catch (error) {
		console.error("Enregistrement impossible", error);
		return false;
	}
}

/**
 * Expose la sauvegarde du document au processus principal, qui l'appelle
 * (via `executeJavaScript`) quand l'utilisateur choisit « Enregistrer et quitter ».
 */
export function initializeElectronHost(saveDocument: () => Promise<boolean>): void {
	if (!isElectronHost()) return;
	globalWithElectron[ELECTRON_SAVE_BEFORE_CLOSE_GLOBAL] = saveDocument;
}
