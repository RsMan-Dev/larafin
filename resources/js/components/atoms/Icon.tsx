/** A Material Icons ligature, e.g. <Icon name="home" />; size in px overrides the 24px default. */
export default function Icon(props: { name: string; class?: string; size?: number }) {
    return (
        <span
            class={`material-icons ${props.class ?? ''}`}
            style={props.size ? { 'font-size': `${props.size}px` } : undefined}
            aria-hidden="true"
        >
            {props.name}
        </span>
    );
}
