<script setup lang="ts">
defineProps<{ lines: string[] }>();
</script>

<template>
    <main class="mx-auto max-w-6xl px-6 py-10">
        <header class="flex items-end justify-between">
            <div>
                <h1 class="text-2xl font-semibold text-zinc-900">日志</h1>
                <p class="mt-1 text-sm text-zinc-500">data/logs/hyper.jsonl（最近 200 行）</p>
            </div>
            <a class="text-sm text-zinc-600 underline" href="/">返回</a>
        </header>

        <pre class="mt-6 max-h-[70vh] overflow-auto rounded-xl bg-zinc-950 p-4 text-xs leading-5 text-zinc-100">{{ lines.join('\n') || '暂无日志' }}</pre>
    </main>
</template>
