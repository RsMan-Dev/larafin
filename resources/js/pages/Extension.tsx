import AppShell from '../components/templates/AppShell';
import Slot from '../extensions/Slot';

/** A page an extension draws through `host.page`; it receives the path after `/web/extensions/<id>/`. */
export default function Extension(props: { id: string; path: string }) {

    return (
        <AppShell back>
            <Slot name={`page:${props.id}`} ctx={props.path} />
        </AppShell>
    );
}
