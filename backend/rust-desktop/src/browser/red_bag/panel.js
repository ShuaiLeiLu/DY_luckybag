(nodes, panel) => {
    const matches = panel.getRootNode().querySelectorAll('.scale_container');
    if (!panel.isConnected || matches.length !== 1 || matches[0] !== panel) {
        return 'null';
    }
    const visible = element => {
        const bounds = element.getBoundingClientRect();
        return bounds.width > 0 && bounds.height > 0 && getComputedStyle(element).visibility === 'visible';
    };
    const claims = [];
    const parts = [];
    const confirmations = [];
    let clock;
    for (const node of nodes) {
        if (node.tagName === 'RAW-TEXT') {
            parts.push(node.textContent);
        } else if (node.matches('x-view.snatch_button_container')) {
            claims.push(node);
        } else if (node.matches('x-view.count_down_canvas_container_exp') &&
            !clock && /[0-9]/.test(node.textContent)) {
            clock = node;
        }
        if (node.matches('.root-button-area-right-container')) {
            confirmations.push(node);
        }
    }
    return JSON.stringify({
        visible: visible(panel),
        claimCount: claims.length,
        claimVisible: claims.length === 1 && visible(claims[0]),
        parts,
        countdownPresent: !!clock,
        countdown: clock && visible(clock) ? clock.textContent : null,
        confirmationCount: confirmations.length,
        confirmationText: confirmations.length === 1 ? confirmations[0].closest('lynx-wrapper')?.innerText : null,
    });
}
