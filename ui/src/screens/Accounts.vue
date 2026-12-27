<script setup lang="ts">
import { nextTick, ref } from "vue";
import type { AccountView, AppSnapshot, StoreId } from "../contract/contract";
import { useSettings } from "../lib/settings";
import { accountText, canLogin, MODES, STORES } from "../lib/text";
import { past } from "../lib/time";
import EpicConsent from "../parts/EpicConsent.vue";
import ModePicker from "../parts/ModePicker.vue";
import { app, login, logout } from "../store";

const props = defineProps<{ snapshot: AppSnapshot }>();

const { draft, save } = useSettings(() => props.snapshot);
/** Epic pas encore connecté : ce que razzia déclarera se lit avant le bouton. */
const declares = (account: AccountView): boolean => account.store === "epic" && account.state !== "connected";

const leaving = ref<StoreId | null>(null);
const dialog = ref<HTMLDialogElement>();

const busy = (account: AccountView): boolean => account.busy || app.pending.has(`login:${account.store}`);

async function ask(store: StoreId): Promise<void> {
  leaving.value = store;
  await nextTick();
  dialog.value?.showModal();
}
function confirm(): void {
  const store = leaving.value;
  dialog.value?.close();
  if (store) void logout(store);
}
</script>

<template>
  <header>
    <h1 class="screen-title">Comptes</h1>
    <p class="dim prose">Vous vous connectez sur la vraie page de chaque boutique. razzia ne voit ni votre mot de passe ni vos codes.</p>
  </header>
  <ul class="accounts">
    <li v-for="account in snapshot.accounts" :key="account.store" :class="{ declares: declares(account) }">
      <h2 class="screen-title">{{ STORES[account.store].name }}</h2>
      <div class="text">
        <template v-if="!canLogin(account.store)">
          <p>Sans connexion</p>
          <p class="dim small">
            {{
              snapshot.settings.modes[account.store] === "off"
                ? `${STORES[account.store].name} est désactivé dans les réglages.`
                : "razzia vous prévient quand un jeu est offert, vous l’ajoutez vous-même."
            }}
          </p>
        </template>
        <template v-else-if="busy(account)">
          <p>Fenêtre de connexion ouverte</p>
          <p class="dim small">Terminez dans la fenêtre {{ STORES[account.store].from }}, ou fermez-la pour annuler.</p>
        </template>
        <template v-else>
          <p>{{ accountText(account.state, account.store, snapshot.settings.modes[account.store]).what }}</p>
          <p v-if="accountText(account.state, account.store, snapshot.settings.modes[account.store]).todo" class="dim small">
            {{ accountText(account.state, account.store, snapshot.settings.modes[account.store]).todo }}
          </p>
          <p v-else class="dim small">
            {{ MODES[snapshot.settings.modes[account.store]]
            }}<template v-if="account.checked_at">, vérifié {{ past(account.checked_at, app.now) }}</template>
          </p>
        </template>
        <template v-if="declares(account)">
          <EpicConsent class="small consent" />
          <ModePicker v-model="draft.modes.epic" store="epic" aria-describedby="epic-consent" @update:model-value="save" />
        </template>
      </div>
      <div v-if="canLogin(account.store)" class="buttons">
        <button
          v-if="account.state !== 'connected'"
          :class="account.state === 'expired' && snapshot.settings.modes[account.store] !== 'off' && !busy(account) ? 'go' : 'quiet'"
          type="button"
          :aria-disabled="busy(account)"
          @click="busy(account) || login(account.store)"
        >
          {{ account.state === "disconnected" ? "Se connecter" : "Se reconnecter"
          }}<span class="sr"> à {{ STORES[account.store].name }}</span>
        </button>
        <button
          v-if="account.state !== 'disconnected'"
          class="quiet"
          type="button"
          :aria-disabled="busy(account) || app.pending.has(`logout:${account.store}`)"
          @click="busy(account) || ask(account.store)"
        >
          Se déconnecter<span class="sr">{{ ` ${STORES[account.store].from}` }}</span>
        </button>
      </div>
    </li>
  </ul>

  <dialog ref="dialog" aria-labelledby="leave" @close="leaving = null">
    <template v-if="leaving">
      <h2 id="leave" class="screen-title">Se déconnecter {{ STORES[leaving].from }} ?</h2>
      <p>
        razzia efface de ce PC votre session et toutes les données de navigation {{ STORES[leaving].from }}. Pour
        que razzia y ait de nouveau accès, il faudra vous reconnecter.
      </p>
      <p class="dim">Les jeux déjà récupérés restent sur votre compte.</p>
      <div class="choice">
        <button class="quiet" type="button" autofocus @click="dialog?.close()">Annuler</button>
        <button class="firm" type="button" @click="confirm">Effacer et se déconnecter</button>
      </div>
    </template>
  </dialog>
</template>

<style scoped>
header p { margin-top: 0.5rem; }
.accounts { max-width: 58rem; }
li { display: grid; grid-template-columns: 7.5rem minmax(0, 1fr) auto; gap: 1.4rem; align-items: center; min-height: 6.4rem; padding: 1rem 0; border-top: 1px solid var(--line); }
li:last-child { border-bottom: 1px solid var(--line); }
.buttons { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 0.5rem; }
.buttons .go { padding: 0.5rem 0.9rem; font-size: 1rem; }
.declares { align-items: start; }
.declares .text { grid-column: 2 / -1; }
.declares .buttons { grid-column: 2 / -1; justify-content: flex-start; }
.consent { max-width: 65ch; margin: 0.8rem 0 0.9rem; }
.text p { text-wrap: pretty; }

dialog { max-width: min(34rem, calc(100vw - 3rem)); padding: 1.8rem; border: 1px solid var(--line); border-radius: 14px; background: var(--bg); color: var(--text); }
dialog::backdrop { background: rgb(0 0 0 / 0.62); }
dialog p { margin-top: 0.9rem; text-wrap: pretty; }
.choice { display: flex; justify-content: flex-end; flex-wrap: wrap; gap: 0.6rem; margin-top: 1.6rem; }
.firm { padding: 0.5rem 0.9rem; border: 0; border-radius: 8px; background: var(--text); color: var(--side); font-weight: 600; }
.firm:hover { background: #fff; }
</style>
