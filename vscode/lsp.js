// The language server's client: starts juku-lsp, the SDK's language server
// (docs/lsp.md), one for each workspace folder, speaks LSP to them on their
// stdin and stdout, and gives VS Code what they answer: errors, going to
// names, hovers, outlines, completion, operands, renaming, folding,
// addresses and cycles. Written by hand, as the debug adapter's side is, so
// that the extension needs no npm (package.py); VS Code's own types do the
// rest.
'use strict';

const vscode = require('vscode');
const { spawn } = require('child_process');
const { Rpc } = require('./rpc');
const { findProgram } = require('./tools');

const SELECTOR = [{ language: 'juku-asm', scheme: 'file' }];
// How long a shutdown may take before the server is stopped.
const STOP_TIMEOUT_MS = 2000;
// A server that stops this many times in this long is not started again.
const MAX_RESTARTS = 3;
const RESTART_WINDOW_MS = 3 * 60 * 1000;
// How long after a change the addresses and cycles are asked for again:
// the server assembles once the typing has paused for 200 ms.
const HINTS_DELAY_MS = 400;

// The settings a server takes (docs/lsp.md, Settings): its folder's, which
// in a window with several folders can be the folder's own. Hovers' line
// numbers are always links here: VS Code opens them.
function settings(folder) {
    const c = vscode.workspace.getConfiguration('juku', folder ? folder.uri : undefined);
    return {
        mainFiles: c.get('mainFiles', []),
        includePaths: c.get('includePaths', []),
        inlayHints: c.get('inlayHints', false),
        hoverLinks: true,
    };
}

// LSP's values as VS Code's.
const position = (p) => new vscode.Position(p.line, p.character);
const range = (r) => new vscode.Range(position(r.start), position(r.end));
const location = (l) => new vscode.Location(vscode.Uri.parse(l.uri), range(l.range));
// LSP's kinds count from 1, VS Code's from 0.
const symbolKind = (k) => k - 1;

function documentSymbol(s) {
    const symbol = new vscode.DocumentSymbol(s.name, s.detail || '', symbolKind(s.kind), range(s.range), range(s.selectionRange));
    symbol.children = (s.children || []).map(documentSymbol);
    return symbol;
}

// A call hierarchy item, with the server's own, which is what it is asked
// about.
function callItem(s) {
    const item = new vscode.CallHierarchyItem(symbolKind(s.kind), s.name, s.detail || '', vscode.Uri.parse(s.uri), range(s.range), range(s.selectionRange));
    item.lsp = s;
    return item;
}

function mine(doc) {
    return doc.languageId === 'juku-asm' && doc.uri.scheme === 'file';
}

// The key of a workspace folder's server; '' for the files in none.
const key = (folder) => (folder ? folder.uri.toString() : '');

// One juku-lsp: for a workspace folder, with that folder's settings, or,
// with `folder` null, for the files in no folder.
class Server {
    constructor(client, folder) {
        this.client = client;
        this.folder = folder;
        this.diagnostics = vscode.languages.createDiagnosticCollection('juku-asm');
        this.rpc = null;
        this.child = null;
        this.ready = false;
        this.stopping = false;
        this.stops = [];
    }

    get name() {
        return this.folder ? `juku-lsp (${this.folder.name})` : 'juku-lsp';
    }

    // The server, once it has answered `initialize`.
    get running() {
        return this.rpc !== null && this.ready;
    }

    // Whether `uri` is this server's: in its folder, or in none.
    owns(uri) {
        return key(vscode.workspace.getWorkspaceFolder(uri)) === key(this.folder);
    }

    async start() {
        const { output } = this.client;
        this.ready = false;
        this.stopping = false;
        const exe = this.client.exe;
        const child = spawn(exe, ['--stdio'], { stdio: ['pipe', 'pipe', 'pipe'] });
        this.child = child;
        const rpc = new Rpc((bytes) => child.stdin.write(bytes), {
            notification: (method, params) => this.notification(method, params),
            request: () => null,
        });
        this.rpc = rpc;
        child.stdout.on('data', (chunk) => rpc.receive(chunk));
        child.stderr.on('data', (chunk) => output.append(chunk.toString()));
        child.stdin.on('error', () => {});
        child.on('error', (e) => {
            output.appendLine(`${this.name} (${exe}) could not be started: ${e.message}`);
            rpc.close(e);
        });
        child.on('exit', (code) => {
            rpc.close();
            if (this.rpc === rpc) {
                this.rpc = null;
                this.diagnostics.clear();
                if (!this.stopping) {
                    this.stopped(code);
                }
            }
        });
        const folders = this.folder ? [{ uri: this.folder.uri.toString(), name: this.folder.name }] : null;
        try {
            await rpc.request('initialize', {
                processId: process.pid,
                clientInfo: { name: 'Juku for VS Code' },
                rootUri: folders ? folders[0].uri : null,
                workspaceFolders: folders,
                initializationOptions: settings(this.folder),
                capabilities: {
                    general: { positionEncodings: ['utf-16'] },
                    textDocument: { documentSymbol: { hierarchicalDocumentSymbolSupport: true } },
                },
            });
        } catch (e) {
            output.appendLine(`${this.name} did not start: ${e.message}`);
            return;
        }
        rpc.notify('initialized', {});
        this.ready = true;
        for (const doc of vscode.workspace.textDocuments) {
            if (mine(doc) && this.owns(doc.uri)) {
                this.opened(doc);
            }
        }
    }

    async stop() {
        const { rpc, child } = this;
        this.stopping = true;
        this.rpc = null;
        this.diagnostics.dispose();
        if (!rpc || !child) {
            return;
        }
        const timeout = new Promise((resolve) => setTimeout(resolve, STOP_TIMEOUT_MS));
        await Promise.race([rpc.request('shutdown', null).catch(() => {}), timeout]);
        rpc.notify('exit', null);
        setTimeout(() => child.kill(), STOP_TIMEOUT_MS);
    }

    // The server stopped by itself: started again, unless it keeps doing so.
    stopped(code) {
        const now = Date.now();
        this.stops = this.stops.filter((t) => now - t < RESTART_WINDOW_MS).concat([now]);
        this.client.output.appendLine(`${this.name} stopped (exit code ${code}).`);
        if (this.stops.length <= MAX_RESTARTS) {
            this.start();
        } else {
            const where = this.folder ? ` for ${this.folder.name}` : '';
            vscode.window.showErrorMessage(`The Juku language server${where} keeps stopping, and is not started again.`, 'Show Output').then((choice) => {
                if (choice) {
                    this.client.output.show();
                }
            });
        }
    }

    notification(method, params) {
        if (method === 'textDocument/publishDiagnostics') {
            const list = params.diagnostics.map((d) => {
                const diagnostic = new vscode.Diagnostic(range(d.range), d.message, vscode.DiagnosticSeverity.Error);
                diagnostic.source = d.source;
                return diagnostic;
            });
            this.diagnostics.set(vscode.Uri.parse(params.uri), list);
        } else if (method === 'window/logMessage' || method === 'window/showMessage') {
            this.client.output.appendLine(params.message);
        }
    }

    // A request, or nothing if the server is not running.
    async ask(method, params) {
        if (!this.running) {
            return null;
        }
        return this.rpc.request(method, params);
    }

    opened(doc) {
        if (this.running) {
            this.rpc.notify('textDocument/didOpen', {
                textDocument: { uri: doc.uri.toString(), languageId: 'juku-asm', version: doc.version, text: doc.getText() },
            });
        }
    }

    changed(doc) {
        if (this.running) {
            this.rpc.notify('textDocument/didChange', {
                textDocument: { uri: doc.uri.toString(), version: doc.version },
                contentChanges: [{ text: doc.getText() }],
            });
        }
    }

    closed(doc) {
        if (this.running) {
            this.rpc.notify('textDocument/didClose', { textDocument: { uri: doc.uri.toString() } });
        }
    }

    // A source file changed on disk: 1 made, 2 changed, 3 deleted.
    onDisk(uri, type) {
        if (this.running) {
            this.rpc.notify('workspace/didChangeWatchedFiles', { changes: [{ uri: uri.toString(), type }] });
        }
    }

    configured() {
        if (this.running) {
            this.rpc.notify('workspace/didChangeConfiguration', { settings: { juku: settings(this.folder) } });
        }
    }
}

// The servers: one for each workspace folder, started with the extension,
// so that each folder has its own settings and its relative paths are from
// it; and one for the files in no folder, started when one is opened. A
// document and a request about it go to the server of its folder.
class Client {
    constructor() {
        this.output = vscode.window.createOutputChannel('Juku Language Server');
        this.hintsChanged = new vscode.EventEmitter();
        this.servers = new Map();
        this.exe = null;
        this.warned = false;
        this.hintsTimer = null;
    }

    start() {
        if (!vscode.workspace.getConfiguration('juku').get('lsp.enabled', true)) {
            return;
        }
        this.exe = findProgram('lsp.path', 'juku-lsp');
        if (!this.exe) {
            if (!this.warned) {
                this.warned = true;
                vscode.window.showWarningMessage(
                    "juku-lsp, the SDK's language server, is not on the PATH: install the SDK's commands (build.sh install), " +
                        'or name it in the juku.lsp.path setting. Without it, .asm files have colors but no errors or names.',
                );
            }
            return;
        }
        for (const folder of vscode.workspace.workspaceFolders || []) {
            this.add(folder);
        }
        for (const doc of vscode.workspace.textDocuments) {
            this.opened(doc);
        }
    }

    add(folder) {
        const server = new Server(this, folder);
        this.servers.set(key(folder), server);
        server.start();
        return server;
    }

    async stop() {
        const servers = [...this.servers.values()];
        this.servers.clear();
        this.exe = null;
        await Promise.all(servers.map((s) => s.stop()));
    }

    async restart() {
        await this.stop();
        this.start();
        this.hintsChanged.fire();
    }

    // The server of `uri`'s folder; for a file in none, that server, started
    // the first time.
    serverOf(uri) {
        const folder = vscode.workspace.getWorkspaceFolder(uri);
        const server = this.servers.get(key(folder));
        if (server || folder || !this.exe) {
            return server || null;
        }
        return this.add(null);
    }

    // A request about a document, or a call hierarchy item, sent to its
    // server; nothing if that is not running.
    async ask(method, params) {
        const uri = params.textDocument ? params.textDocument.uri : params.item && params.item.uri;
        const server = uri && this.serverOf(vscode.Uri.parse(uri));
        return server ? server.ask(method, params) : null;
    }

    // A request about the workspace: every server's answers in one list.
    async askAll(method, params) {
        const answers = await Promise.all([...this.servers.values()].map((s) => s.ask(method, params).catch(() => null)));
        return answers.flatMap((a) => a || []);
    }

    opened(doc) {
        if (mine(doc)) {
            const server = this.serverOf(doc.uri);
            if (server) {
                server.opened(doc);
            }
        }
    }

    changed(doc) {
        if (mine(doc)) {
            const server = this.serverOf(doc.uri);
            if (server) {
                server.changed(doc);
            }
            clearTimeout(this.hintsTimer);
            this.hintsTimer = setTimeout(() => this.hintsChanged.fire(), HINTS_DELAY_MS);
        }
    }

    closed(doc) {
        const server = mine(doc) && this.servers.get(key(vscode.workspace.getWorkspaceFolder(doc.uri)));
        if (server) {
            server.closed(doc);
        }
    }

    // A source file changed on disk, told to its folder's server only: a
    // server takes a file it is told of as its own. The others look for
    // changes to the files they include themselves (docs/lsp.md, Main files).
    onDisk(uri, type) {
        const server = this.servers.get(key(vscode.workspace.getWorkspaceFolder(uri)));
        if (server) {
            server.onDisk(uri, type);
        }
    }

    // The settings changed: each server whose folder's settings did is
    // given them.
    configured(event) {
        for (const server of this.servers.values()) {
            if (event.affectsConfiguration('juku', server.folder ? server.folder.uri : undefined)) {
                server.configured();
            }
        }
        this.hintsChanged.fire();
    }
}

// The position's request params.
const at = (doc, pos) => ({ textDocument: { uri: doc.uri.toString() }, position: { line: pos.line, character: pos.character } });
const docOnly = (doc) => ({ textDocument: { uri: doc.uri.toString() } });

function providers(client) {
    return [
        vscode.languages.registerDefinitionProvider(SELECTOR, {
            async provideDefinition(doc, pos) {
                const result = await client.ask('textDocument/definition', at(doc, pos));
                return (result || []).map(location);
            },
        }),
        vscode.languages.registerReferenceProvider(SELECTOR, {
            async provideReferences(doc, pos, context) {
                const params = { ...at(doc, pos), context: { includeDeclaration: context.includeDeclaration } };
                return ((await client.ask('textDocument/references', params)) || []).map(location);
            },
        }),
        vscode.languages.registerHoverProvider(SELECTOR, {
            async provideHover(doc, pos) {
                const result = await client.ask('textDocument/hover', at(doc, pos));
                return result ? new vscode.Hover(new vscode.MarkdownString(result.contents.value), range(result.range)) : null;
            },
        }),
        vscode.languages.registerDocumentSymbolProvider(SELECTOR, {
            async provideDocumentSymbols(doc) {
                return ((await client.ask('textDocument/documentSymbol', docOnly(doc))) || []).map(documentSymbol);
            },
        }),
        vscode.languages.registerWorkspaceSymbolProvider({
            async provideWorkspaceSymbols(query) {
                const result = (await client.askAll('workspace/symbol', { query })) || [];
                return result.map((s) => new vscode.SymbolInformation(s.name, symbolKind(s.kind), s.containerName || '', location(s.location)));
            },
        }),
        vscode.languages.registerCallHierarchyProvider(SELECTOR, {
            async prepareCallHierarchy(doc, pos) {
                return ((await client.ask('textDocument/prepareCallHierarchy', at(doc, pos))) || []).map(callItem);
            },
            async provideCallHierarchyIncomingCalls(item) {
                const result = (await client.ask('callHierarchy/incomingCalls', { item: item.lsp })) || [];
                return result.map((c) => new vscode.CallHierarchyIncomingCall(callItem(c.from), c.fromRanges.map(range)));
            },
            async provideCallHierarchyOutgoingCalls(item) {
                const result = (await client.ask('callHierarchy/outgoingCalls', { item: item.lsp })) || [];
                return result.map((c) => new vscode.CallHierarchyOutgoingCall(callItem(c.to), c.fromRanges.map(range)));
            },
        }),
        vscode.languages.registerCompletionItemProvider(
            SELECTOR,
            {
                async provideCompletionItems(doc, pos) {
                    const result = (await client.ask('textDocument/completion', at(doc, pos))) || [];
                    return result.map((i) => {
                        const item = new vscode.CompletionItem(i.label, i.kind - 1);
                        item.detail = i.detail;
                        if (i.textEdit) {
                            item.range = range(i.textEdit.range);
                            item.insertText = i.textEdit.newText;
                        }
                        return item;
                    });
                },
            },
            '.',
        ),
        vscode.languages.registerSignatureHelpProvider(
            SELECTOR,
            {
                async provideSignatureHelp(doc, pos) {
                    const result = await client.ask('textDocument/signatureHelp', at(doc, pos));
                    if (!result) {
                        return null;
                    }
                    const help = new vscode.SignatureHelp();
                    help.signatures = result.signatures.map((s) => {
                        const doc = s.documentation ? new vscode.MarkdownString(s.documentation.value) : undefined;
                        const info = new vscode.SignatureInformation(s.label, doc);
                        info.parameters = s.parameters.map((p) => new vscode.ParameterInformation(p.label));
                        return info;
                    });
                    help.activeSignature = result.activeSignature;
                    help.activeParameter = result.activeParameter;
                    return help;
                },
            },
            ' ',
            ',',
        ),
        vscode.languages.registerRenameProvider(SELECTOR, {
            async prepareRename(doc, pos) {
                const result = await client.ask('textDocument/prepareRename', at(doc, pos));
                if (!result) {
                    throw new Error('No name to rename here.');
                }
                return { range: range(result.range), placeholder: result.placeholder };
            },
            async provideRenameEdits(doc, pos, newName) {
                const result = await client.ask('textDocument/rename', { ...at(doc, pos), newName });
                const edit = new vscode.WorkspaceEdit();
                for (const [uri, edits] of Object.entries((result && result.changes) || {})) {
                    for (const e of edits) {
                        edit.replace(vscode.Uri.parse(uri), range(e.range), e.newText);
                    }
                }
                return edit;
            },
        }),
        vscode.languages.registerFoldingRangeProvider(SELECTOR, {
            async provideFoldingRanges(doc) {
                const result = (await client.ask('textDocument/foldingRange', docOnly(doc))) || [];
                return result.map((r) => {
                    const kind = r.kind === 'comment' ? vscode.FoldingRangeKind.Comment : vscode.FoldingRangeKind.Region;
                    return new vscode.FoldingRange(r.startLine, r.endLine, kind);
                });
            },
        }),
        vscode.languages.registerInlayHintsProvider(SELECTOR, {
            onDidChangeInlayHints: client.hintsChanged.event,
            async provideInlayHints(doc, r) {
                const params = { ...docOnly(doc), range: { start: { line: r.start.line, character: 0 }, end: { line: r.end.line, character: 0 } } };
                const result = (await client.ask('textDocument/inlayHint', params)) || [];
                return result.map((h) => {
                    const hint = new vscode.InlayHint(position(h.position), h.label);
                    hint.paddingLeft = !!h.paddingLeft;
                    return hint;
                });
            },
        }),
    ];
}

function activate(context) {
    const client = new Client();
    const watcher = vscode.workspace.createFileSystemWatcher('**/*.{asm,inc}');
    context.subscriptions.push(
        client.output,
        client.diagnostics,
        watcher,
        watcher.onDidCreate((uri) => client.onDisk(uri, 1)),
        watcher.onDidChange((uri) => client.onDisk(uri, 2)),
        watcher.onDidDelete((uri) => client.onDisk(uri, 3)),
        vscode.workspace.onDidOpenTextDocument((doc) => client.opened(doc)),
        vscode.workspace.onDidChangeTextDocument((e) => client.changed(e.document)),
        vscode.workspace.onDidCloseTextDocument((doc) => client.closed(doc)),
        vscode.workspace.onDidChangeConfiguration((e) => {
            if (e.affectsConfiguration('juku.lsp')) {
                client.restart();
            } else if (e.affectsConfiguration('juku')) {
                client.configured(e);
            }
        }),
        vscode.workspace.onDidChangeWorkspaceFolders(() => client.restart()),
        vscode.commands.registerCommand('juku.restartLanguageServer', () => client.restart()),
        ...providers(client),
        { dispose: () => client.stop() },
    );
    client.start();
    return client;
}

module.exports = { activate };
