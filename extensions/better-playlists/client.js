// The Playlists page as home-style rows: the watch-later list first; a card's menu removes its entry (the menu knows the playlist).
export default function (host) {
    var FIELDS = 'PrimaryImageAspectRatio,Overview,DateCreated,ChildCount,RecursiveItemCount';
    var json = function (r) { return r.ok ? r.json() : Promise.reject(r.status); };

    host.filter('library.tabs', function (tabs, ctx) {
        var view = ctx && ctx.view;
        return view && view.CollectionType === 'playlists' ? [{ key: 'rows', label: host.t('tab'), ext: true }].concat(tabs) : tabs;
    });

    host.slot('library.pane', function (el, ctx) {
        if (!ctx || ctx.tab !== 'rows') return;
        var gone = false;
        var undos = [];
        var box = document.createElement('div');
        el.append(box);
        var prefs = host.api('/DisplayPreferences/usersettings?client=emby').then(json).catch(function () { return { CustomPrefs: {} }; });
        var lists = host.api('/Items?IncludeItemTypes=Playlist&Recursive=true&SortBy=SortName').then(json).then(function (d) { return d.Items; });
        Promise.all([prefs, lists]).then(function (r) {
            if (gone) return;
            var later = r[0].CustomPrefs && r[0].CustomPrefs.watchLaterPlaylist;
            var items = r[1].filter(function (l) { return l.Id === later; }).concat(r[1].filter(function (l) { return l.Id !== later; }));
            if (!items.length) return box.append(Object.assign(document.createElement('p'), { className: 'empty', textContent: host.t('empty') }));
            items.forEach(function (l) {
                var row = document.createElement('div');
                box.append(row);
                undos.push(host.mount(row, host.ui.Shelf, {
                    title: l.Name,
                    href: '/web/items/' + l.Id,
                    shape: 'portrait',
                    menu: { playlistId: l.Id },
                    load: function () {
                        return host.api('/Playlists/' + l.Id + '/Items?fields=' + FIELDS + '&imageTypeLimit=1&enableImageTypes=Primary,Backdrop,Thumb').then(json);
                    },
                }));
            });
        }, function () {
            if (!gone) box.append(Object.assign(document.createElement('p'), { className: 'empty', textContent: host.t('empty') }));
        });
        return function () {
            gone = true;
            undos.forEach(function (undo) { undo(); });
        };
    });
}
