import { Link, usePage } from '../../lib/inertia';
import Icon from '../atoms/Icon';

// `exact` entries tell home tabs apart by their query; the others match their path whatever the tab.
export default function NavEntry(props: { href: string; icon: string; label: string; exact?: boolean }) {
    const page = usePage();
    const here = () => (props.exact ? page.url : page.url.split('?')[0]) === props.href;
    return (
        <Link
            href={props.href}
            class="drawer-entry"
            data-nav
            aria-current={here() ? 'page' : undefined}
        >
            <Icon name={props.icon} class="mr-4 text-muted" />
            <span class="truncate">{props.label}</span>
        </Link>
    );
}
