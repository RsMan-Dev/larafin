// Where to watch: the services that offer a movie or series in the user's country, each with its logo; a click opens the TMDB page.

const KINDS = ['flatrate', 'free', 'ads', 'rent', 'buy'];
const TYPES = ['Movie', 'Series'];

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
// The country of the browser's language (fr-FR gives FR), US otherwise.
const regionOf = (language) => {
    const m = /-([a-z]{2})(-|$)/i.exec(language || '');
    return m ? m[1].toUpperCase() : 'US';
};

export default function (host) {
    const t = host.t;
    const json = (r) => (r.ok ? r.json() : Promise.reject(r.status));
    // The route's refusals: no key set (503), key refused (400), TMDB silent (502).
    const reasons = { 503: 'unset', 400: 'refused', 502: 'failed' };

    host.slot('item.sections', (el, item) => {
        if (!item || !TYPES.includes(item.Type)) return;
        let gone = false;
        const box = tag('div', 'wtw');
        el.append(box);
        host.fetch(`/item/${item.Id}?region=${regionOf(navigator.language)}`).then(json).then((d) => !gone && show(box, d), (status) => !gone && fail(box, reasons[status]));
        return () => {
            gone = true;
            box.remove();
        };
    });

    function show(box, d) {
        const groups = KINDS.map((kind) => [kind, d.offers.filter((o) => o.type === kind)]).filter((g) => g[1].length);
        if (!groups.length) return;
        box.append(tag('h2', 'wtw-title', t('title')));
        for (const [kind, list] of groups) {
            const row = tag('div', 'wtw-row');
            row.append(tag('span', 'wtw-kind', t(kind)));
            for (const offer of list) row.append(offerNode(offer, d.link));
            box.append(row);
        }
        box.append(tag('p', 'wtw-credit', t('credit')));
    }

    // The administrator alone learns why the offers are missing; the others see no section.
    function fail(box, key) {
        if (!key) return;
        host.api('/Users/Me').then(json).then((me) => {
            if (me.Policy && me.Policy.IsAdministrator) box.append(tag('p', 'wtw-credit', t(key)));
        }, () => undefined);
    }

    function offerNode(offer, link) {
        const node = tag(link ? 'a' : 'span', 'wtw-offer');
        node.title = offer.name;
        if (link) Object.assign(node, { href: link, target: '_blank', rel: 'noopener' });
        if (offer.logo) {
            const img = Object.assign(tag('img', 'wtw-logo'), { src: offer.logo, width: 40, height: 40 });
            img.alt = offer.name;
            node.append(img);
        } else node.append(tag('span', 'wtw-name', offer.name));
        return node;
    }
}
