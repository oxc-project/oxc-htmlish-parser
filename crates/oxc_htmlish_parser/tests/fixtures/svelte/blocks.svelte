{#if a}
  x
{:else if b}
  y
{:else}
  z
{/if}
{#each items as item, i (item.id)}
  <li>{item}</li>
{:else}
  none
{/each}
{#each xs as { y = z }}{/each}
{#each xs as T[] as x: T, i}{/each}
{#each Array.from({ length: 3 }), i}{i}{/each}
{#each xs}{/each}
{#await p}
  pending
{:then v}
  {v}
{:catch e}
  {e}
{/await}
{#await p then { a, b }}{a}{/await}
{#await a.then(b) catch}{/await}
{#key k}{k}{/key}
{#snippet row<T extends () => void>(item: T, i = ")}{item}{/snippet}
{ #if a}{:else
if b}{/if }
{#each xs/as [a, b], i}{/each}
{#each xs as as}{/each}
{#await c ? then : d then r}{r}{/await}
{#each xs as T[] as x}{/each}
{#await p as Promise<T> then v}{v}{/await}
{#each xs as Array<T> as x}{/each}
