'use strict';

(function () {
  const BOOLEAN_PROPS = new Set(['checked', 'disabled', 'hidden', 'multiple', 'open', 'required', 'readOnly', 'selected']);

  function el(tag, props = {}, ...children) {
    const node = document.createElement(tag);
    if (props && typeof props === 'object') {
      for (const [key, value] of Object.entries(props)) {
        if (value === undefined || value === null && !BOOLEAN_PROPS.has(key)) continue;
        if (key === 'className') {
          if (value) node.className = value;
        } else if (key === 'text') {
          node.textContent = String(value);
        } else if (key === 'attrs') {
          for (const [ak, av] of Object.entries(value)) {
            if (av !== undefined && av !== null) node.setAttribute(ak, String(av));
          }
        } else if (key === 'dataset') {
          for (const [dk, dv] of Object.entries(value)) {
            if (dv !== undefined && dv !== null) node.dataset[dk] = String(dv);
          }
        } else if (key === 'on') {
          for (const [ev, handler] of Object.entries(value)) {
            if (typeof handler === 'function') node.addEventListener(ev, handler);
          }
        } else if (key === 'style' && typeof value === 'object') {
          Object.assign(node.style, value);
        } else if (BOOLEAN_PROPS.has(key)) {
          node[key] = Boolean(value);
        } else {
          node[key] = value;
        }
      }
    }
    for (const child of children.flat()) {
      if (child === undefined || child === null || child === false) continue;
      node.append(child);
    }
    return node;
  }

  function icon(name, size = 16, className = 'icon') {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('class', className);
    svg.setAttribute('width', String(size));
    svg.setAttribute('height', String(size));
    svg.setAttribute('aria-hidden', 'true');
    const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
    use.setAttribute('href', `#icon-${name}`);
    svg.append(use);
    return svg;
  }

  function Button({
    id, label, variant = '', size = '', iconName = '', disabled = false,
    hidden = false, type = 'button', title = '', className = '',
    attrs = {}, dataset = {}, onClick,
  } = {}) {
    const classes = [variant, size === 'sm' ? 'btn-sm' : size === 'xs' ? 'btn-xs' : '', className]
      .filter(Boolean).join(' ');
    const children = [];
    if (iconName) children.push(icon(iconName, size === 'xs' ? 14 : 15));
    if (label) children.push(label);
    return el('button', {
      id,
      type,
      className: classes,
      disabled,
      hidden,
      title: title || undefined,
      attrs,
      dataset,
      on: onClick ? { click: onClick } : undefined,
    }, ...children);
  }

  function IconButton({ id, label, iconName, size = 'xs', disabled = false, hidden = false, className = '', onClick } = {}) {
    return Button({
      id,
      iconName,
      size,
      disabled,
      hidden,
      title: label,
      className: `icon-btn ${className}`.trim(),
      attrs: { 'aria-label': label },
      onClick,
    });
  }

  function SegmentedControl({
    id, ariaLabel, items = [], value, size = 'sm', pill = false, fill = false,
    role = 'group', itemRole, datasetKey, className = '', onChange,
  } = {}) {
    const wrap = el('div', {
      id,
      className: [
        'mac-segmented',
        pill ? 'mac-segmented--pill' : '',
        fill ? 'mac-segmented--fill' : '',
        className,
      ].filter(Boolean).join(' '),
      attrs: { role, 'aria-label': ariaLabel },
    });

    const buttons = items.map(item => {
      const active = item.value === value;
      const itemDataset = { ...(item.dataset || {}) };
      if (datasetKey) itemDataset[datasetKey] = item.value;
      const stateAttr = itemRole === 'tab' ? 'aria-selected' : 'aria-pressed';
      const btn = el('button', {
        id: item.id,
        type: 'button',
        className: [
          'mac-segmented__item',
          item.className || '',
          active ? 'is-active' : '',
        ].filter(Boolean).join(' '),
        dataset: itemDataset,
        attrs: {
          ...(itemRole ? { role: itemRole } : {}),
          [stateAttr]: String(active),
        },
        text: item.label,
      });
      btn.addEventListener('click', () => {
        if (typeof onChange === 'function') onChange(item.value, btn);
      });
      return btn;
    });

    wrap.append(...buttons);
    return wrap;
  }

  function Switch({ id, checked = false, disabled = false, ariaLabel, className = '', dataset = {}, onChange } = {}) {
    return el('input', {
      id,
      type: 'checkbox',
      className: `mac-switch ${className}`.trim(),
      checked,
      disabled,
      dataset,
      attrs: ariaLabel ? { 'aria-label': ariaLabel } : {},
      on: onChange ? { change: onChange } : undefined,
    });
  }

  function Checkbox({ id, label, checked = false, disabled = false, name, value, className = '', dataset = {}, onChange } = {}) {
    const input = el('input', {
      id,
      type: 'checkbox',
      name,
      value,
      checked,
      disabled,
      dataset,
      on: onChange ? { change: onChange } : undefined,
    });
    const textNode = typeof label === 'string' ? el('span', { text: label }) : label;
    return el('label', { className: `checkbox-row ${className}`.trim() }, input, textNode);
  }

  function Radio({ id, name, value, label, checked = false, disabled = false, className = '', onChange } = {}) {
    const input = el('input', {
      id,
      type: 'radio',
      name,
      value,
      checked,
      disabled,
      on: onChange ? { change: onChange } : undefined,
    });
    return el('label', { className: `radio-row ${className}`.trim() }, input, el('span', { text: label }));
  }

  function StackField({ label, control, hint, className = '', id, hidden = false } = {}) {
    return el('label', { id, hidden, className: `stack-field ${className}`.trim() },
      el('span', { text: label }),
      control,
      hint ? el('small', { className: 'muted', text: hint }) : null
    );
  }

  function GroupBox({ id, title, titleId, description, descriptionId, headerActions, rows = [], body, className = '' } = {}) {
    const header = title ? el('div', { className: 'mac-group-box__header' },
      el('div', {},
        el('div', { id: titleId, className: 'mac-group-box__title', text: title }),
        description !== undefined
          ? el('div', { id: descriptionId, className: 'mac-group-box__desc', text: description, hidden: !description })
          : null
      ),
      headerActions || null
    ) : null;

    return el('section', { id, className: `mac-group-box ${className}`.trim() },
      header,
      body || null,
      ...rows
    );
  }

  function StatusBadge({ id, text, tone = 'neutral', className = '' } = {}) {
    const toneClass = tone === 'running' ? 'status-tag--running'
      : tone === 'warning' ? 'status-tag--warning'
      : tone === 'error' ? 'status-tag--error'
      : '';
    return el('span', { id, className: `status-tag ${toneClass} ${className}`.trim(), text });
  }

  function KpiStrip({ id, ariaLabel, cells = [], trailing = null, className = '' } = {}) {
    const grid = el('div', { className: 'account-summary__grid' },
      ...cells.map(c => el('div', { className: `mac-kpi ${c.className || ''}`.trim() },
        el('span', { text: c.label }),
        el('strong', { id: c.valueId, className: c.valueClass || '', text: c.initial ?? '0' })
      ))
    );
    return el('div', { id, className: `mac-summary-strip ${className}`.trim(), attrs: { 'aria-label': ariaLabel } },
      grid,
      trailing
    );
  }

  function ModalSheet({
    id, titleId, title, size = 'md', role = 'dialog', closable = true,
    closeButtonId, closeAriaLabel = '关闭', body, footer, className = '', cardClassName = '', onClose,
  } = {}) {
    const closeBtn = closable
      ? IconButton({ id: closeButtonId, label: closeAriaLabel, iconName: 'close', onClick: onClose })
      : null;
    const card = el('div', { className: `mac-sheet mac-sheet--${size} ${cardClassName}`.trim() },
      el('div', { className: 'mac-sheet__header' },
        el('h3', { id: titleId, className: 'mac-sheet__title', text: title }),
        closeBtn
      ),
      body,
      footer ? el('div', { className: 'mac-sheet__footer' }, footer) : null
    );
    const backdrop = el('div', {
      id,
      hidden: true,
      className: `mac-modal-backdrop ${className}`.trim(),
      attrs: { role, 'aria-modal': 'true', 'aria-labelledby': titleId },
      on: onClose ? { click: event => { if (event.target === backdrop) onClose(); } } : undefined,
    }, card);
    return backdrop;
  }

  function MultiSelect({ id, selectId, placeholder = '请选择', emptyText = '暂无选项', onChange } = {}) {
    let options = [];
    let selectedValues = new Set();
    let isOpen = false;
    let isDisabled = false;

    const nativeSelect = el('select', { id: selectId, multiple: true, hidden: true, attrs: { 'aria-hidden': 'true', tabindex: '-1' } });
    const tagsEl = el('span', { id: id ? `${id}-tags` : undefined, className: 'mac-multiselect__tags' });
    const caretEl = el('span', { className: 'mac-multiselect__caret', attrs: { 'aria-hidden': 'true' } });
    const triggerEl = el('button', {
      id: id ? `${id}-trigger` : undefined,
      type: 'button',
      className: 'mac-multiselect__trigger',
      attrs: { 'aria-haspopup': 'listbox', 'aria-expanded': 'false' },
    }, tagsEl, caretEl);
    const menuEl = el('div', {
      id: id ? `${id}-menu` : undefined,
      className: 'mac-multiselect__menu',
      hidden: true,
      attrs: { role: 'listbox', 'aria-multiselectable': 'true' },
    });
    const root = el('div', { id, className: 'mac-multiselect' }, nativeSelect, triggerEl, menuEl);

    function setOpen(open) {
      isOpen = Boolean(open) && !isDisabled;
      triggerEl.setAttribute('aria-expanded', String(isOpen));
      menuEl.hidden = !isOpen;
    }

    function notifyChange() {
      if (typeof onChange === 'function') onChange(new Set(selectedValues));
    }

    function render() {
      nativeSelect.replaceChildren(...options.map(opt => {
        const option = new Option(opt.label, String(opt.value), false, selectedValues.has(String(opt.value)));
        option.disabled = Boolean(opt.disabled);
        return option;
      }));

      const chosen = options.filter(opt => selectedValues.has(String(opt.value)));
      tagsEl.replaceChildren(...(chosen.length
        ? chosen.map(opt => {
          const removeBtn = el('button', {
            type: 'button',
            className: 'mac-multiselect__tag-remove',
            text: '×',
            attrs: { 'aria-label': `移除 ${opt.label}` },
            on: {
              click: event => {
                event.stopPropagation();
                if (isDisabled) return;
                selectedValues.delete(String(opt.value));
                render();
                notifyChange();
              },
            },
          });
          return el('span', { className: 'mac-multiselect__tag' }, el('span', { text: opt.label }), removeBtn);
        })
        : [el('span', { className: 'mac-multiselect__placeholder', text: placeholder })]));

      menuEl.replaceChildren(...(options.length
        ? options.map(opt => {
          const val = String(opt.value);
          const isSelected = selectedValues.has(val);
          const optBtn = el('button', {
            type: 'button',
            disabled: Boolean(opt.disabled),
            className: `mac-multiselect__option${isSelected ? ' is-selected' : ''}`,
            attrs: { role: 'option', 'aria-selected': String(isSelected) },
            on: {
              click: event => {
                event.stopPropagation();
                if (opt.disabled || isDisabled) return;
                if (selectedValues.has(val)) selectedValues.delete(val);
                else selectedValues.add(val);
                render();
                notifyChange();
              },
            },
          }, el('span', { text: opt.label }), el('span', { text: isSelected ? '✓' : '' }));
          return optBtn;
        })
        : [el('div', { className: 'mac-multiselect__empty', text: emptyText })]));
    }

    document.addEventListener('click', event => {
      if (isOpen && !root.contains(event.target)) setOpen(false);
    });

    render();

    return {
      root,
      trigger: triggerEl,
      setOptions(nextOptions) {
        options = Array.isArray(nextOptions) ? nextOptions : [];
        const valid = new Set(options.filter(o => !o.disabled).map(o => String(o.value)));
        selectedValues = new Set([...selectedValues].filter(v => valid.has(v)));
        render();
      },
      getSelected() {
        return new Set(selectedValues);
      },
      setSelected(values) {
        selectedValues = new Set([...values].map(String));
        render();
      },
      clear() {
        selectedValues.clear();
        render();
      },
      setDisabled(disabled) {
        isDisabled = Boolean(disabled);
        triggerEl.disabled = isDisabled;
        if (isDisabled) setOpen(false);
      },
      isOpen: () => isOpen,
      setOpen,
    };
  }

  function mountSplitters({ layout, colSplitter, groupPanel, rowSplitter, storageKey = 'home_group_panel_height' } = {}) {
    if (layout && colSplitter && groupPanel) {
      colSplitter.addEventListener('dblclick', () => layout.style.removeProperty('--group-panel-width'));
      colSplitter.addEventListener('pointerdown', event => {
        event.preventDefault();
        colSplitter.setPointerCapture(event.pointerId);
        const startX = event.clientX;
        const startW = groupPanel.getBoundingClientRect().width;
        const onMove = e => {
          const next = Math.max(170, Math.min(360, Math.round(startW + (e.clientX - startX))));
          layout.style.setProperty('--group-panel-width', `${next}px`);
        };
        const onUp = () => {
          colSplitter.removeEventListener('pointermove', onMove);
          colSplitter.removeEventListener('pointerup', onUp);
        };
        colSplitter.addEventListener('pointermove', onMove);
        colSplitter.addEventListener('pointerup', onUp);
      });
    }
    if (groupPanel && rowSplitter) {
      const savedShare = localStorage.getItem(storageKey);
      if (savedShare) groupPanel.style.setProperty('--group-list-share', savedShare);
      rowSplitter.addEventListener('dblclick', () => {
        groupPanel.style.removeProperty('--group-list-share');
        localStorage.removeItem(storageKey);
      });
      rowSplitter.addEventListener('pointerdown', event => {
        event.preventDefault();
        rowSplitter.setPointerCapture(event.pointerId);
        const rect = groupPanel.getBoundingClientRect();
        const onMove = e => {
          const ratio = Math.max(24, Math.min(78, Math.round(((e.clientY - rect.top - 38) / Math.max(1, rect.height - 44)) * 100)));
          const val = `${ratio}%`;
          groupPanel.style.setProperty('--group-list-share', val);
          try { localStorage.setItem(storageKey, val); } catch { /* ignore */ }
        };
        const onUp = () => {
          rowSplitter.removeEventListener('pointermove', onMove);
          rowSplitter.removeEventListener('pointerup', onUp);
        };
        rowSplitter.addEventListener('pointermove', onMove);
        rowSplitter.addEventListener('pointerup', onUp);
      });
    }
  }

  function confirm({
    title = '确认操作',
    content = '',
    okText = '确定',
    cancelText = '取消',
    danger = false,
  } = {}) {
    return new Promise(resolve => {
      let settled = false;
      const titleId = `zui-confirm-title-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      const finish = value => {
        if (settled) return;
        settled = true;
        document.removeEventListener('keydown', onKeyDown, true);
        sheet.remove();
        resolve(value);
      };
      const onKeyDown = event => {
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          finish(false);
        }
      };
      const body = content
        ? el('div', { className: 'mac-sheet__body' },
            typeof content === 'string' ? el('p', { className: 'zui-confirm__content', text: content }) : content
          )
        : el('div', { className: 'mac-sheet__body' });
      const cancelBtn = Button({ label: cancelText, size: 'sm', onClick: () => finish(false) });
      const okBtn = Button({
        label: okText,
        variant: danger ? 'danger' : 'primary',
        size: 'sm',
        onClick: () => finish(true),
      });
      const footer = [cancelBtn, okBtn];
      const sheet = ModalSheet({
        titleId,
        title,
        size: 'sm',
        role: 'alertdialog',
        closable: true,
        body,
        footer,
        onClose: () => finish(false),
      });
      sheet.hidden = false;
      document.body.append(sheet);
      document.addEventListener('keydown', onKeyDown, true);
      okBtn.focus();
    });
  }

  window.ZUI = Object.freeze({
    el,
    icon,
    Button,
    IconButton,
    SegmentedControl,
    Switch,
    Checkbox,
    Radio,
    StackField,
    GroupBox,
    StatusBadge,
    KpiStrip,
    ModalSheet,
    MultiSelect,
    mountSplitters,
    confirm,
  });
})();
