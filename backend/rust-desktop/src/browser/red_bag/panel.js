(nodes, panel) => {
    if (!panel.isConnected) {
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
            /[0-9]/.test(node.textContent)) {
            if (!clock || (!visible(clock) && visible(node))) {
                clock = node;
            }
        }
        if (node.matches('.root-button-area-right-container')) {
            confirmations.push(node);
        }
    }
    const confirmTexts = [...new Set(
        confirmations.map(node => node.closest('lynx-wrapper')?.innerText).filter(Boolean)
    )];
    return JSON.stringify({
        visible: visible(panel),
        claimCount: claims.length,
        claimVisible: claims.some(visible),
        parts,
        countdownPresent: !!clock,
        countdown: clock && visible(clock) ? clock.textContent : null,
        confirmationCount: confirmTexts.length,
        confirmationText: confirmTexts.length === 1 ? confirmTexts[0] : null,
    });
}
