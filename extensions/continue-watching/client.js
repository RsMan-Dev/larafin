// Plex's "Remove from Continue Watching": the resume position goes back to 0, the played state is kept.
export default function (host) {
    host.filter('item.menu', function (commands, ctx) {
        var item = ctx && ctx.item;
        var data = item && item.UserData;
        if (!data || data.Played || !(data.PlaybackPositionTicks > 0)) return commands;
        return commands.concat([{
            id: 'continue-watching.remove',
            name: host.t('remove'),
            icon: 'remove_from_queue',
            run: function () {
                return host.api('/UserItems/' + item.Id + '/UserData', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ PlaybackPositionTicks: 0 }),
                }).then(function (r) {
                    if (!r.ok) throw r.status;
                    return 'removed';
                }).catch(function () {
                    host.toast(host.t('failed'), 'error');
                    return 'none';
                });
            },
        }]);
    });
}
