interface Props {
    error: { status: number; message: string };
}

export default function Error(props: Props) {
    return (
        <main class="flex min-h-screen items-center justify-center gap-4 bg-black text-neutral-300">
            <span class="border-r border-white/20 pr-4 text-lg font-medium text-white">{props.error.status}</span>
            <p class="text-sm">{props.error.message}</p>
        </main>
    );
}
