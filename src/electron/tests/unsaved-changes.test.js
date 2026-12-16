import { describe, expect, test } from "bun:test";
import { EventEmitter } from "events";
import {
	CLOSE_CHOICES,
	guardUnsavedChanges,
	registerUnsavedChangesHandlers,
	sanitizeFileName,
	saveFileWithDialog,
} from "../unsaved-changes.js";

function createHarness({ choice, saved = true }) {
	const app = Object.assign(new EventEmitter(), { quitCalls: 0 });
	app.quit = () => app.quitCalls++;
	const contents = Object.assign(new EventEmitter(), {
		scripts: [],
		executeJavaScript: async (script) => {
			contents.scripts.push(script);
			return saved;
		},
	});
	const window = Object.assign(new EventEmitter(), { webContents: contents, closeCalls: 0 });
	window.close = () => window.closeCalls++;
	const dialog = {
		prompts: 0,
		showMessageBox: async () => {
			dialog.prompts++;
			return { response: choice };
		},
	};
	registerUnsavedChangesHandlers({
		app,
		dialog,
		ipcMain: { handle() {} },
		BrowserWindow: { fromWebContents: () => window },
	});
	guardUnsavedChanges(window, { app, dialog });

	const vetoClose = async () => {
		let allowed = false;
		const listeners = contents.listeners("will-prevent-unload");
		await Promise.all(listeners.map((listener) => listener({ preventDefault: () => (allowed = true) })));
		return allowed;
	};
	return { app, contents, window, dialog, vetoClose };
}

describe("unsaved changes guard", () => {
	test("cancel keeps the window open", async () => {
		const { window, vetoClose } = createHarness({ choice: CLOSE_CHOICES.CANCEL });
		expect(await vetoClose()).toBe(false);
		expect(window.closeCalls).toBe(0);
	});

	test("discard closes the window and lets the next unload through", async () => {
		const { window, vetoClose } = createHarness({ choice: CLOSE_CHOICES.DISCARD });
		await vetoClose();
		expect(window.closeCalls).toBe(1);
		expect(await vetoClose()).toBe(true);
	});

	test("save closes only after the editor reports a successful save", async () => {
		const { window, contents, vetoClose } = createHarness({ choice: CLOSE_CHOICES.SAVE });
		await vetoClose();
		expect(contents.scripts).toHaveLength(1);
		expect(window.closeCalls).toBe(1);
	});

	test("an abandoned save keeps the window open and cancels a pending quit", async () => {
		const { app, window, vetoClose } = createHarness({ choice: CLOSE_CHOICES.SAVE, saved: false });
		app.emit("before-quit");
		await vetoClose();
		expect(window.closeCalls).toBe(0);
		window.emit("closed");
		expect(app.quitCalls).toBe(0);
	});

	test("resumes an interrupted quit once the window is closed", async () => {
		const { app, window, vetoClose } = createHarness({ choice: CLOSE_CHOICES.DISCARD });
		app.emit("before-quit");
		await vetoClose();
		window.emit("closed");
		expect(app.quitCalls).toBe(1);
	});

	test("does not stack prompts while one is already open", async () => {
		const { dialog, vetoClose } = createHarness({ choice: CLOSE_CHOICES.CANCEL });
		await Promise.all([vetoClose(), vetoClose()]);
		expect(dialog.prompts).toBe(1);
	});
});

describe("native .af save", () => {
	const app = { getPath: () => "/home/user/Documents" };

	test("writes the content where the user chose", async () => {
		const writes = [];
		const dialog = { showSaveDialog: async (_window, options) => ({ canceled: false, filePath: options.defaultPath }) };
		const saved = await saveFileWithDialog({
			app,
			dialog,
			window: null,
			request: { suggestedName: "Tri.af", content: "{}" },
			writeFile: async (...args) => writes.push(args),
		});
		expect(saved).toBe(true);
		expect(writes).toEqual([["/home/user/Documents/Tri.af", "{}", "utf8"]]);
	});

	test("reports a cancelled dialog as not saved", async () => {
		const dialog = { showSaveDialog: async () => ({ canceled: true }) };
		expect(await saveFileWithDialog({ app, dialog, window: null, request: { suggestedName: "a", content: "{}" } })).toBe(false);
	});

	test("sanitizes suggested names", () => {
		expect(sanitizeFileName("../../etc/passwd")).toBe("passwd.af");
		expect(sanitizeFileName("Mon algo")).toBe("Mon algo.af");
		expect(sanitizeFileName("a:b?.af")).toBe("a_b_.af");
		expect(sanitizeFileName("")).toBe("Algorithme.af");
	});
});
