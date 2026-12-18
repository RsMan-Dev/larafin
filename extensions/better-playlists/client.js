// Two special playlists per user (watch later, listen later): a menu command adds to them, and the Playlists page shows them as home-style rows first; a card's menu removes its entry (the menu knows the playlist).
export default function (host) {
    var FIELDS = 'PrimaryImageAspectRatio,Overview,DateCreated,ChildCount,RecursiveItemCount';
    var WATCH = ['Movie', 'Episode', 'Series', 'Season', 'Video', 'MusicVideo', 'BoxSet'];
    var LISTEN = ['Audio', 'MusicAlbum', 'MusicArtist'];
    var json = function (r) { return r.ok ? r.json() : Promise.reject(r.status); };
    var known = { watch: null, listen: null };
    var refresh = null;

    // The special lists' ids; a failure keeps the last ones.
    var lists = function () {
        return host.fetch('/lists').then(json).then(function (d) { return (known = d); }, function () { return known; });
    };
    // The watch-later id the core kept in the display preferences, adopted by the server on the first add.
    var legacy = function () {
        return host.api('/DisplayPreferences/usersettings?client=emby').then(json).then(function (p) {
            return (p.CustomPrefs && p.CustomPrefs.watchLaterPlaylist) || undefined;
        }, function () { return undefined; });
    };

    lists();

    host.filter('item.menu', function (commands, ctx) {
        var item = ctx && ctx.item;
        var kind = !item ? null : WATCH.indexOf(item.Type) >= 0 ? 'watch' : LISTEN.indexOf(item.Type) >= 0 ? 'listen' : null;
        if (!kind) return commands;
        var inList = ((ctx.ctx && ctx.ctx.memberOf) || []).some(function (m) { return m.Id === known[kind]; });
        if (inList) return commands;
        return commands.concat([{
            id: 'better-playlists.' + kind,
            group: 'top',
            name: host.t(kind === 'watch' ? 'addWatch' : 'addListen'),
            icon: kind === 'watch' ? 'schedule' : 'headphones',
            run: function () {
                return (kind === 'watch' ? legacy() : Promise.resolve(undefined)).then(function (old) {
                    return host.fetch('/lists/' + kind + '/items?ids=' + item.Id + (old ? '&legacy=' + old : ''), { method: 'POST' }).then(json).then(function (d) {
                        known[kind] = d.id;
                        host.toast(host.t('added', { name: d.name }));
                        return 'changed';
                    });
                }).catch(function () {
                    host.toast(host.t('failed'), 'error');
                    return 'none';
                });
            },
        }]);
    });

    host.slot('library.pane', function (el, ctx) {
        if (!ctx || ctx.tab !== 'rows') return;
        var gone = false;
        var turn = 0;
        var undos = [];
        var box = document.createElement('div');
        el.append(box);
        var build = function () {
            var mine = ++turn;
            undos.splice(0).forEach(function (undo) { undo(); });
            box.replaceChildren();
            var playlists = host.api('/Items?IncludeItemTypes=Playlist&Recursive=true&SortBy=SortName').then(json).then(function (d) { return d.Items; });
            Promise.all([lists(), playlists]).then(function (r) {
                if (gone || mine !== turn) return;
                var special = [r[0].watch, r[0].listen].filter(Boolean);
                var items = special.map(function (id) { return r[1].find(function (l) { return l.Id === id; }); }).filter(Boolean)
                    .concat(r[1].filter(function (l) { return special.indexOf(l.Id) < 0; }));
                if (!items.length) return box.append(Object.assign(document.createElement('p'), { className: 'empty', textContent: host.t('empty') }));
                items.forEach(function (l) {
                    var row = document.createElement('div');
                    box.append(row);
                    undos.push(host.mount(row, host.ui.Shelf, {
                        title: l.Name,
                        href: '/web/items/' + l.Id,
                        family: 'wide',
                        menu: { playlistId: l.Id },
                        load: function () {
                            return host.api('/Playlists/' + l.Id + '/Items?fields=' + FIELDS + '&imageTypeLimit=1&enableImageTypes=Primary,Backdrop,Thumb').then(json);
                        },
                    }));
                });
            }, function () {
                if (!gone && mine === turn) box.append(Object.assign(document.createElement('p'), { className: 'empty', textContent: host.t('empty') }));
            });
        };
        refresh = build;
        build();
        return function () {
            gone = true;
            refresh = null;
            undos.forEach(function (undo) { undo(); });
        };
    });

    // The server says a list lost what was seen: the page, when shown, reloads its rows.
    host.onMessage(function (data) {
        if (refresh && JSON.parse(data).changed) refresh();
    });
}
