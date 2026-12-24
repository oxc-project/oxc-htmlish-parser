<script lang="ts">
  import ItemCard from "./ItemCard.svelte";
  let { items = [], load }: { items: Item[]; load: () => Promise<string> } = $props();
  let query = $state("");
  const shown = $derived(items.filter((item) => item.name.includes(query)));
</script>

<svelte:head><title>Items — 世界 🎉</title></svelte:head>

{#snippet row(item, index)}
  {@const label = `${index}: ${item.name}`}
  <li class="row {item.kind}" class:active={item.active} style:color={item.color}>
    <ItemCard {item} {...item.props} onclick={() => select(item)}>{label}</ItemCard>
  </li>
{/snippet}

<input bind:value={query} use:focus={{ delay: 100 }} placeholder="Search" />
{#if shown.length > 0}
  <ul transition:fade|local={{ duration: 200 }}>
    {#each shown as item, i (item.id)}
      {@render row(item, i)}
    {:else}
      <li>Nothing</li>
    {/each}
  </ul>
{:else if query}
  <p>No match for "{query}"</p>
{/if}
{#await load()}
  <p>Loading</p>
{:then text}
  {@html text}
{:catch error}
  <p>{error.message}</p>
{/await}

<style>
  .row { display: grid; gap: 1rem; }
</style>
