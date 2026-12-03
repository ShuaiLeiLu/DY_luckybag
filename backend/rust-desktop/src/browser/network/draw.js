(node) => {
    if (!node.isConnected || node !== document.querySelector('#lottery_close_cotainer')) {
        return JSON.stringify({current: false, joined: false, won: false, lost: false});
    }
    const visible = element => element.getClientRects().length > 0
        && getComputedStyle(element).visibility === 'visible';
    const elements = Array.from(node.querySelectorAll('*'));
    const hasText = text => elements.some(element => element.textContent.trim() === text && visible(element));
    const item = Array.from(node.querySelectorAll('.KAiGrPfN')).find(visible)?.innerText.trim();
    const diamond = Array.from(node.querySelectorAll('div')).find(element =>
        Array.from(element.childNodes).some(child =>
            child.nodeType === Node.TEXT_NODE && child.textContent.includes('获得') && child.textContent.includes('钻'))
        && visible(element));
    const amount = diamond?.innerText.trim().replace(/\s+/g, ' ').match(/^获得 *([0-9]+) *钻/);
    const diamonds = diamond ? Number(amount?.[1] ?? 0) : null;
    return JSON.stringify({
        current: true,
        joined: elements.some(element => element.tagName === 'DIV' && Array.from(element.childNodes)
            .some(child => child.nodeType === Node.TEXT_NODE && child.textContent === '已参与') && visible(element)),
        won: hasText('恭喜你！'),
        lost: hasText('没抽中福袋'),
        item: item && [...item].length <= 160 && !item.includes('\x00') ? item : null,
        diamonds: diamonds !== null && diamonds <= 1000000000 ? diamonds : null,
    });
}
