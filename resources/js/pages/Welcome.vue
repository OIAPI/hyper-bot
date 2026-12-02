<script setup lang="ts">
defineProps<{
    name?: string;
    laravelVersion?: string;
}>();
</script>

<template>
    <main class="mx-auto flex min-h-screen max-w-3xl flex-col justify-center gap-8 px-6">
        <header>
            <p class="text-sm font-medium tracking-wide text-zinc-500">HYPER BOT v4</p>
            <h1 class="mt-2 text-3xl font-semibold text-zinc-900">{{ name ?? 'Hyper Bot' }}</h1>
            <p class="mt-2 text-zinc-600">Rust + Laravel Rust + 万物皆插件 + Satori</p>
        </header>

        <nav class="flex flex-wrap gap-3">
            <a class="rounded-lg bg-zinc-900 px-4 py-2 text-sm text-white" href="/plugins">插件</a>
            <a class="rounded-lg border border-zinc-300 px-4 py-2 text-sm text-zinc-800" href="/logs">日志</a>
            <a class="rounded-lg border border-zinc-300 px-4 py-2 text-sm text-zinc-800" href="/settings">设置</a>
        </nav>

        <p class="text-xs text-zinc-400">Laravel Rust {{ laravelVersion }}</p>
    </main>
</template>
