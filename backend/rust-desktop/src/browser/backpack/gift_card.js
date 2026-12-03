([destination, target, names]) => {
    const room = new URL(destination);
    if (room.origin !== location.origin
        || room.pathname.replace(/\/$/, '') !== location.pathname.replace(/\/$/, '')) return false;
    const normalize = (value) => String(value || '')
        .normalize('NFKC')
        .replace(/\s+/g, '')
        .replace(/[（(][^）)]*[）)]$/, '')
        .trim();
    const targetKey = normalize(target);
    if (!targetKey) return false;
    const apiEntries = names.map((name) => ({ name, key: normalize(name) })).filter((entry) => entry.key);
    const visible = (element) => {
        if (!element?.getClientRects().length) return false;
        const style = getComputedStyle(element);
        return style.visibility === 'visible' && style.opacity !== '0';
    };
    const backpackTabs = Array.from(document.querySelectorAll('[role="tab"]')).filter((tab) =>
        visible(tab) && (tab.textContent || '').includes('背包'));
    const hasSelection = backpackTabs.some((tab) => tab.hasAttribute('aria-selected'));
    const selected = backpackTabs.filter((tab) => tab.getAttribute('aria-selected') === 'true');
    if (hasSelection && !selected.length) return false;
    const linkedPanels = (hasSelection ? selected : backpackTabs)
        .map((tab) => tab.getAttribute('aria-controls'))
        .filter(Boolean);
    const panels = Array.from(document.querySelectorAll('[role="tabpanel"]'));
    const roots = panels.filter((element) =>
        element.getAttribute('aria-hidden') !== 'true' && visible(element)
        && (!linkedPanels.length || linkedPanels.includes(element.id)));
    if (!roots.length) {
        if (panels.length || linkedPanels.length) return false;
        roots.push(document.body);
    }

    const values = (card) => {
        const keys = new Set();
        for (const image of card.querySelectorAll('img')) {
            keys.add(normalize(image.alt));
            keys.add(normalize(image.title));
        }
        for (const element of card.querySelectorAll('span, div, p')) {
            if (!element.children.length && visible(element)) keys.add(normalize(element.textContent));
        }
        return keys;
    };

    const findCard = (anchor, root) => {
        let card = anchor.tagName === 'IMG' ? anchor.parentElement : anchor;
        while (card && card !== root && card !== document.body) {
            if (card.querySelector('img') && card.textContent.includes('过期')) {
                const { width, height } = card.getBoundingClientRect();
                if (width > 20 && height > 20 && visible(card)) {
                    const keys = values(card);
                    const known = apiEntries.filter((entry) => keys.has(entry.key));
                    if (known.every((entry) => entry.name === target)) return card;
                }
            }
            card = card.parentElement;
        }
        return null;
    };

    for (const root of roots) {
        const anchors = [];
        for (const image of root.querySelectorAll('img')) {
            const key = normalize(image.alt || image.title);
            if (key && visible(image)) anchors.push([image, key]);
        }
        for (const element of root.querySelectorAll('span, div, p')) {
            if (element.children.length || !visible(element)) continue;
            const key = normalize(element.textContent);
            if (key) anchors.push([element, key]);
        }
        for (const [anchor, key] of anchors) {
            const card = key === targetKey && findCard(anchor, root);
            if (card) {
                card.click();
                return true;
            }
        }
        const matches = new Set();
        for (const [anchor, key] of anchors) {
            if (key.length < 2 || !(key.includes(targetKey) || targetKey.includes(key))) continue;
            const card = findCard(anchor, root);
            if (card) matches.add(card);
        }
        if (matches.size === 1) {
            matches.values().next().value.click();
            return true;
        }
    }
    return false;
}
