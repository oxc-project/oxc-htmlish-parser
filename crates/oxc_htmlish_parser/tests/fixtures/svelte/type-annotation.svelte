<script lang="ts"></script>
{#each xs as x: A extends (infer U)[] ? U : never}{/each}
{#each xs as x: keyof (A), i (x)}{/each}
{#each xs as x: new (a: A) => B}{/each}
{#each xs as x: A.new (x)}{/each}
{#each xs as x: import("a").T}{/each}
{#each xs as x: (Foo) (x.id)}{/each}
{#each xs as x: (a: A) => B, i (x)}{/each}
