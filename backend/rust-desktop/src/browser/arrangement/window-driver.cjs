const positions = {};
const contexts = ['first', 'second', 'third'];
let pending = Buffer.alloc(0);
let closingPage;
let waitForClose;

function send(message) {
    const body = Buffer.from(JSON.stringify(message));
    const size = Buffer.alloc(4);
    size.writeUInt32LE(body.length);
    process.stdout.write(Buffer.concat([size, body]));
}

function create(parent, guid, type, initializer = {}) {
    send({ guid: parent, method: '__create__', params: { guid, type, initializer } });
}

function receive({ id, guid, method, params }) {
    const result = (value) => send({ id, result: value });
    const reject = (message) => send({ id, error: { error: { message } } });
    if (method === 'initialize') {
        create('', 'playwright', 'Playwright', { chromium: { guid: 'chromium' } });
        create('playwright', 'chromium', 'BrowserType', { executablePath: 'fixture' });
        for (const context of contexts) {
            const page = { guid: `${context}-page` };
            create('chromium', context, 'BrowserContext');
            create(context, page.guid, 'Page');
            send({ guid: context, method: 'page', params: { page } });
        }
        return result({ playwright: { guid: 'playwright' } });
    }
    if (method === 'newCDPSession') {
        return result({ session: { guid: `${guid}-cdp` } });
    }
    if (method === 'detach') return result({});
    if (method === 'close' && guid.endsWith('-page')) {
        closingPage = guid;
        result({});
        if (waitForClose) waitForClose({});
        return;
    }
    if (method === 'fixtureWaitClose') {
        if (closingPage) return result({});
        waitForClose = result;
        return;
    }
    if (method === 'fixtureReleaseClose' && closingPage) {
        send({guid:closingPage, method:'close', params:{}});
        return result({});
    }
    if (method === 'fixturePositions') return result(positions);
    if (method !== 'send') return reject(`unexpected driver command ${method}`);

    const windowId = contexts.indexOf(guid.replace(/-cdp$/, '')) + 1;
    switch (params.method) {
        case 'Browser.getWindowForTarget':
            return result({ result: { windowId, bounds: { windowState: windowId === 2 ? '' : 'normal' } } });
        case 'Browser.setWindowBounds':
            if (windowId === 1) return reject('window manager refused the bounds');
            if (params.params.bounds.windowState) return reject('unexpected window state change');
            positions[windowId] = params.params.bounds;
            return result({ result: {} });
        case 'Browser.getWindowBounds':
            return result({ result: { bounds: { width: 450, height: 360 } } });
        default:
            return reject(`unexpected window command ${params.method}`);
    }
}

process.stdin.on('data', (chunk) => {
    pending = Buffer.concat([pending, chunk]);
    while (pending.length >= 4) {
        const size = pending.readUInt32LE();
        if (pending.length < 4 + size) return;
        receive(JSON.parse(pending.subarray(4, 4 + size).toString()));
        pending = pending.subarray(4 + size);
    }
});
