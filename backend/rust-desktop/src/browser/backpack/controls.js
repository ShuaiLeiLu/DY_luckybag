(name) => {
    const visible = (element) => {
        if (!element?.getClientRects().length) return false;
        const style = getComputedStyle(element);
        return style.visibility === 'visible' && style.opacity !== '0';
    };
    const text = (element) => element?.textContent?.trim() || '';
    const first = (selector, matches) =>
        Array.from(document.querySelectorAll(selector)).find((element) => visible(element) && matches(element));
    let target;
    switch (name) {
        case 'more':
            target = first('div.e6kEVm7K', (element) => text(element.querySelector('div')).includes('更多'))
                || first('span, div, button', (element) => text(element) === '更多');
            break;
        case 'ready':
            return Array.from(document.querySelectorAll('div, span, [role="tab"]')).some((element) =>
                text(element).includes('背包'))
                || Array.from(document.querySelectorAll('div.MpMjTPWU')).some((element) => /[xX×]\d+/.test(text(element)));
        case 'tab':
            target = first('[role="tab"]', (element) => text(element).includes('背包'))
                || first('div, span', (element) => !element.children.length && text(element) === '背包');
            break;
        case 'close': {
            const path = 'path[d="M9 17l8-8M9 9l8 8"]';
            const candidates = [
                document.querySelector(path)?.closest('svg'),
                document.querySelector(path),
                document.querySelector('[class*="close"][class*="gift"] svg'),
                document.querySelector('[class*="gift"] [class*="close"] svg'),
                document.querySelector('[aria-label="Close"]'),
                document.querySelector('[aria-label="关闭"]'),
            ].filter(visible);
            target = candidates.find((element) => {
                const { width, height } = element.getBoundingClientRect();
                return width > 0 && height > 0 && width <= 80 && height <= 80;
            }) || candidates[0];
            break;
        }
        default:
            return null;
    }
    if (!target) return null;
    const rect = target.getBoundingClientRect();
    const x = rect.left + rect.width / 2;
    const y = rect.top + rect.height / 2;
    const hit = document.elementFromPoint(x, y);
    return target.contains(hit) ? [x, y] : null;
}
