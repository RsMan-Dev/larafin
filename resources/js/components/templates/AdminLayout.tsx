import type { JSX } from 'solid-js';
import AppShell from './AppShell';
import AdminNav from '../organisms/AdminNav';

/** Admin frame: the shell's pinned admin side bar on desktop, its drawer on mobile. */
export default function AdminLayout(props: { section: string; title: string; children: JSX.Element }) {
    return (
        <AppShell title={props.title} pinned nav={<AdminNav />} actions={<></>}>
            <div class="mx-auto max-w-6xl">
                <h1 class="mb-6 text-2xl font-light">{props.title}</h1>
                {props.children}
            </div>
        </AppShell>
    );
}
