# Interface utilisateur : design system et fondations

Ce document est la référence de l'**interface** : le design system Material 3 Expressive appliqué à worthfold (couleurs, typographie, formes, mouvement, composants). Le comportement est décrit dans [Expérience utilisateur](ux.md), l'application écran par écran dans [Écrans](screens.md), la protection des données dans [Sécurité](../tech/security.md).

worthfold suit **Material 3 Expressive**, sans en utiliser les composants : pas de bibliothèque de composants ni de composant web JavaScript, seulement du HTML rendu par askama, des classes **Tailwind CSS v4** compilées au build, et htmx pour les mises à jour partielles. Material fournit les règles (rôles de couleur, échelles, états, accessibilité) et les valeurs officielles ; la marque fournit la couleur source. Application aux écrans : [Écrans](screens.md).

Principes :

- **Minimalisme** : un élément ne s'ajoute que s'il sert la lecture ou l'action.
- **Jetons uniquement** : couleurs, tailles de texte, arrondis et courbes de mouvement viennent des jetons ci-dessous, déclarés dans `crates/server/styles/app.css` (`@theme`). Les palettes et échelles par défaut de Tailwind sont désactivées : `bg-red-600`, `text-sm` ou `rounded-2xl` de Tailwind n'existent pas ici, et jamais de valeur arbitraire de **style** (`text-[13px]`, `rounded-[20px]`, `bg-[#0f766e]`). Deux exceptions de **mise en page**, qui ne sont pas des jetons : un rapport d'aspect (`aspect-[720/260]`) et les colonnes d'une grille de formulaire (`md:grid-cols-[1fr_1fr_auto]`).
- **Accessible par défaut** : contrastes WCAG AA, focus toujours visible, cibles de 48 px.
- **Le style sans JavaScript** : Tailwind est un exécutable autonome qui produit une feuille de style au build ; même les ressorts Expressive sont en CSS. Le JavaScript de la page est htmx, pour les échanges avec le serveur, et `app.js` (une quinzaine de lignes : remettre un formulaire à zéro après un succès).

## Référence officielle : m3.material.io

La documentation en ligne de Material 3 ([m3.material.io](https://m3.material.io/)) fait foi pour les **spécifications** (dimensions, couleurs, états, comportements) et les **recommandations** (quand et comment employer un composant). **Avant de concevoir, d'ajouter ou de modifier un composant ou un style, ouvrir sa page** (onglets *Overview*, *Specs*, *Guidelines*, *Accessibility*), s'y conformer, et mettre le lien dans la section de ce document, de [UX](ux.md) ou d'[Écrans](screens.md) qui le décrit. Un écart reste possible, mais il s'écrit et se justifie (voir « Écart assumé » plus bas).

Chaque section ci-dessous commence par ses pages officielles. Si un lien ne répond plus, la page a changé de place : la retrouver depuis le menu du site et corriger le lien.

## Sources des valeurs

| Domaine | Source |
|---|---|
| Couleurs | Material Color Utilities (port Rust `material-colors`), schéma *Tonal spot*, spécification 2025, couleur source `#0F766E` |
| Formes | `ShapeTokens.kt` de Jetpack Compose Material 3 (androidx) |
| Typographie | `TypeScaleTokens.kt` (androidx) ; police Roboto Flex, police par défaut de M3 Expressive |
| Mouvement | `ExpressiveMotionTokens.kt` (androidx) : ressorts convertis en courbes CSS `linear()` |

Pour changer la couleur de la marque : régénérer les deux schémas (clair et sombre) depuis la nouvelle couleur source avec `material-colors`, remplacer les valeurs dans `app.css`, puis revérifier les contrastes ci-dessous.

## Couleurs

Référence M3 : [système de couleurs](https://m3.material.io/styles/color/system/how-the-system-works), [rôles de couleur](https://m3.material.io/styles/color/roles).

On choisit une couleur par son **rôle**, jamais par son apparence. Utilitaires Tailwind : `bg-<rôle>`, `text-<rôle>`, `border-<rôle>`.

| Rôle | Clair | Sombre | Usage |
|---|---|---|---|
| `primary` | `#1d6a63` | `#9cd1c9` | Bouton principal, liens, courbe du graphique, nom de l'appli |
| `on-primary` | `#e2fffa` | `#0f4843` | Texte sur `primary` |
| `primary-container` | `#a8f0e7` | `#265b55` | Héros du patrimoine net |
| `on-primary-container` | `#045c56` | `#b8eee6` | Texte sur `primary-container` |
| `secondary` | `#4a6460` | `#b1ccc8` | Indicateur de focus |
| `secondary-container` | `#cce8e4` | `#27403d` | Bouton tonal (action secondaire) |
| `on-secondary-container` | `#3d5653` | `#a9c5c0` | Texte sur `secondary-container` |
| `error` | `#a83836` | `#fa746f` | Montants négatifs, action destructive |
| `error-container` | `#fa746f` | `#871f21` | Bandeaux d'erreur, héros d'un patrimoine négatif |
| `on-error-container` | `#6e0a12` | `#ff9993` | Texte sur `error-container` |
| `surface` | `#f6faf8` | `#0a0f0e` | Fond de la page |
| `surface-container-low` | `#eef5f3` | `#0e1514` | Cartes (graphique, liste, formulaires) |
| `on-surface` | `#2a3433` | `#dce8e5` | Texte courant |
| `on-surface-variant` | `#56615f` | `#a2adab` | Texte discret : types, dates, libellés, graduations |
| `outline` | `#727d7b` | `#6d7876` | Contour des champs, ligne du zéro |
| `outline-variant` | `#a9b4b2` | `#3f4a48` | Séparateurs, grille du graphique (décoratif) |
| `tertiary` | `#356579` | `#d9f2ff` | Signalements discrets : « à mettre à jour », « jamais valorisé » |
| `inverse-surface` / `inverse-on-surface` | `#0a0f0e` / `#999e9c` | `#f6faf8` / `#515655` | Snackbar |
| `inverse-primary` | `#9cd1c9` | `#1d6a63` | Bouton de la snackbar (texte sur `inverse-surface`) |

Les autres rôles `tertiary` et niveaux de `surface-container` sont déclarés pour la suite mais pas encore utilisés.

Le thème sombre suit la préférence système (`prefers-color-scheme`) : les mêmes variables changent de valeur, les classes ne changent pas.

### Contrastes mesurés

| Combinaison | Clair | Sombre | Minimum |
|---|---|---|---|
| Texte (`on-surface`) sur carte | 11,6:1 | 14,7:1 | 4,5:1 |
| Texte discret (`on-surface-variant`) sur carte | 5,8:1 | 8,0:1 | 4,5:1 |
| Héros (`on-primary-container` / `primary-container`) | 6,1:1 | 6,1:1 | 4,5:1 |
| Héros négatif, bandeau d'erreur (`on-error-container` / `error-container`) | 4,5:1 | 4,6:1 | 4,5:1 |
| Montant négatif, bouton de suppression (`error`) sur carte | 5,8:1 | 6,9:1 | 4,5:1 |
| Bouton plein (`on-primary` / `primary`) | 6,0:1 | 6,1:1 | 4,5:1 |
| Bouton tonal (`on-secondary-container` / `secondary-container`) | 6,1:1 | 6,1:1 | 4,5:1 |
| Lien (`primary`) sur page / sur carte | 6,1:1 / 5,8:1 | 11,4:1 / 10,9:1 | 4,5:1 |
| Contour de champ (`outline`) sur carte | 3,8:1 | 4,0:1 | 3:1 |
| Focus (`secondary`) sur carte | 5,8:1 | 10,9:1 | 3:1 |
| Signalement (`tertiary`) sur carte | 5,8:1 | 15,9:1 | 4,5:1 |
| Snackbar (`inverse-on-surface` / `inverse-surface`) | 7,1:1 | 7,1:1 | 4,5:1 |
| Bouton de la snackbar (`inverse-primary` / `inverse-surface`) | 11,4:1 | 6,1:1 | 4,5:1 |

Règle : du texte atteint 4,5:1 ; le contour d'un contrôle (champ, bouton sans fond) et l'indicateur de focus atteignent 3:1. `error-container` est au minimum : n'y poser que `on-error-container`, jamais de texte discret.

## Typographie

Référence M3 : [typographie](https://m3.material.io/styles/typography/overview), [échelle et jetons](https://m3.material.io/styles/typography/type-scale-tokens), [polices](https://m3.material.io/styles/typography/fonts).

Police : **Roboto Flex**, variable (graisses 100 à 1000, taille optique automatique), sous-ensemble latin de 85 Ko embarqué dans le binaire et servi par `/static/fonts/roboto-flex-latin.woff2` : aucun appel à Google Fonts. Licence SIL OFL 1.1 (`crates/server/assets/fonts/OFL.txt`). Le sous-ensemble couvre l'espace fine insécable, `€` et le signe moins `−`.

| Rôle M3 | Classe | Taille / interligne | Usage |
|---|---|---|---|
| Display large | `text-display-large` | 57 / 64 px | Patrimoine net, sur ordinateur |
| Display medium | `text-display-medium` | 45 / 52 px | Patrimoine net, sur mobile |
| Headline small | `text-headline-small` | 24 / 32 px | Titre d'une page secondaire |
| Title large | `text-title-large` | 22 / 28 px | Nom de l'application |
| Title medium | `text-title-medium` | 16 / 24 px, 500 | Titres de carte, nom d'un actif, montants de la liste |
| Body large | `text-body-large` | 16 / 24 px | Texte courant, champs |
| Body medium | `text-body-medium` | 14 / 20 px | Texte secondaire, messages |
| Label large | `text-label-large` | 14 / 20 px, 500 | Boutons, surtitres |
| Label medium | `text-label-medium` | 12 / 16 px, 500 | Libellés de champ, dates |

Chaque classe porte la taille, l'interligne, l'approche et, s'il y a lieu, la graisse du rôle. **Emphase Expressive** : une graisse au-dessus du rôle (`font-medium` sur un display, `font-semibold` sur le nom de l'appli), jamais une taille arbitraire. Les montants utilisent `tabular-nums` pour s'aligner. 12 px est la taille minimale.

## Forme

Référence M3 : [échelle des rayons](https://m3.material.io/styles/shape/corner-radius-scale), [morphing de forme](https://m3.material.io/styles/shape/shape-morph).

Échelle M3 Expressive. Utilitaires `rounded-<jeton>`.

| Jeton | Rayon | Usage |
|---|---|---|
| `xs` | 4 px | Champs de formulaire (« outlined ») |
| `sm` | 8 px | — |
| `md` | 12 px | Bouton pendant l'appui (morphing) |
| `lg` | 16 px | Bandeaux d'erreur |
| `lg-increased` | 20 px | — |
| `xl` | 28 px | Cartes |
| `xl-increased` | 32 px | Grandes surfaces mises en avant : héros, carte principale d'une page |
| `2xl` | 48 px | — |
| `full` | pilule | Boutons au repos |

Le contraste des formes fait partie du langage Expressive : grandes surfaces très arrondies, champs presque droits, boutons en pilule.

## Élévation

Référence M3 : [élévation](https://m3.material.io/styles/elevation/overview).

L'interface est plate : la hiérarchie vient des surfaces (`surface` → `surface-container-low` → `primary-container`), pas des ombres. Aucune ombre n'est utilisée pour l'instant.

## Mouvement

Référence M3 : [mouvement](https://m3.material.io/styles/motion/overview/how-it-works), [courbes et durées](https://m3.material.io/styles/motion/easing-and-duration/tokens-specs).

Les ressorts officiels de M3 Expressive sont convertis en courbes CSS `linear()` : le dépassement est réel, sans JavaScript.

| Jeton (`ease-*`) | Ressort (amortissement, raideur) | Durée | Usage |
|---|---|---|---|
| `spatial-fast` | 0,6 ; 800 | 360 ms | Petits éléments : morphing des boutons, points du graphique |
| `spatial` | 0,8 ; 380 (défaut) ou 200 (lent) | 435 ms / 600 ms | Déplacements, changements de taille |
| `effects` | 1,0 ; 3800 / 1600 / 800 | 150 / 230 / 330 ms | Couleurs et opacités (sans dépassement) |

- La courbe d'un ressort ne dépend que de son amortissement ; sa raideur donne la durée.
- **Morphing de forme** : un bouton passe de la pilule (`full`) à `md` pendant l'appui, avec `spatial-fast`.
- La préférence système de réduction des mouvements ramène toutes les transitions à une durée nulle (règle de base dans `app.css`).

## États d'interaction

Référence M3 : [états](https://m3.material.io/foundations/interaction/states/overview), [couches d'état](https://m3.material.io/foundations/interaction/states/state-layers).

| État | Règle |
|---|---|
| Survol | Couche d'état (`state-layer`) : voile de la couleur du contenu à 8 %. Lien : `primary` et souligné |
| Focus clavier | Contour de 3 px en `secondary`, décalé de 2 px, sur tout élément (`:focus-visible`). Un champ montre son focus par un contour `primary` de 2 px |
| Appui | Couche d'état à 10 %, et morphing de la forme pour un bouton |
| Erreur | Bandeau `error-container` avec `role="alert"`, sous le formulaire concerné |
| Chargement | Squelette `animate-pulse` en `surface-container`, à la forme exacte du contenu attendu |

## Composants

Référence M3 : [liste des composants](https://m3.material.io/components) ; la colonne « Page M3 » donne celle de chacun.

Déclarés avec `@utility` dans `app.css`, à utiliser tels quels :

| Classe | Composant M3 | Page M3 | Usage |
|---|---|---|---|
| `btn-filled` | Bouton plein | [Boutons](https://m3.material.io/components/buttons/guidelines) | L'action principale d'un formulaire |
| `btn-tonal` | Bouton tonal | [Boutons](https://m3.material.io/components/buttons/guidelines) | Action fréquente mais secondaire (valoriser un actif) |
| `btn-outlined-error` | Bouton à contour, erreur | [Boutons](https://m3.material.io/components/buttons/guidelines) | Action destructive |
| `btn-text-error` | Bouton texte, erreur | [Boutons](https://m3.material.io/components/buttons/guidelines) | Action destructive secondaire, répétée dans une liste (supprimer une valorisation) |
| `field` | Champ « outlined » | [Champs de texte](https://m3.material.io/components/text-fields/guidelines) | Champs texte, dates et listes déroulantes. Une liste (`select.field`) perd l'apparence du système : flèche M3 dessinée aux couleurs du thème, options en `surface-container` et option choisie en `secondary-container`. Là où le navigateur le permet (`appearance: base-select`), la liste ouverte devient un [menu M3](https://m3.material.io/components/menus/specs) (coins md, élévation 2) ; sinon (Firefox) elle reste native, aux couleurs du thème |
| `field-label` | Libellé de champ | [Champs de texte](https://m3.material.io/components/text-fields/guidelines) | Enveloppe un champ et son libellé |
| `state-layer` | Couche d'état | [Couches d'état](https://m3.material.io/foundations/interaction/states/state-layers) | Tout élément cliquable sans composant dédié |
| `btn-text-snackbar` | Bouton texte de la snackbar | [Snackbar](https://m3.material.io/components/snackbar/guidelines) | L'action « Fermer » d'une snackbar |
| `confirm-dialog` | Boîte de dialogue basique | [Dialogues](https://m3.material.io/components/dialogs/guidelines) | Confirmation d'une suppression (`popover` natif) |
| `snackbar` | Snackbar | [Snackbar](https://m3.material.io/components/snackbar/guidelines) | Confirmation d'une action, qui reste jusqu'à ce qu'on la ferme (voir [UX](ux.md), règle 2) |

Champs obligatoires : dans un formulaire de deux champs ou plus, le libellé d'un champ obligatoire se termine par un astérisque, et une note « * Champ obligatoire. » ouvre le formulaire.

Choix assumé : le libellé d'un champ est posé au-dessus, pas flottant dans le contour (le libellé flottant demande du JavaScript ou des contorsions CSS fragiles). M3 admet ce libellé adjacent s'il reste visible et aligné sur le champ (voir l'[audit de conformité](#audit-de-conformité-à-m3materialio-3-décembre-2026)).

## Accessibilité

Référence M3 : [conception accessible](https://m3.material.io/foundations/accessible-design/overview).

- Contrastes : voir le tableau ci-dessus.
- Cibles : **48 px** au moins pour tout ce qui se touche. Le bouton fait 40 px (petit bouton M3, `min-h-10`) et sa zone cliquable, agrandie par un `::before`, fait 48 px ; le champ fait 56 px (`min-h-14`) ; un lien ou un résumé de `<details>` fait 48 px (`min-h-12`).
- Chaque champ a un libellé, visible ou réservé aux lecteurs d'écran (`sr-only`) quand le contexte le rend évident à l'œil.
- Les messages d'erreur portent `role="alert"`. La langue de la page est `fr`.

## Espacement et mise en page

Référence M3 : [espacement](https://m3.material.io/foundations/layout/grids-spacing/spacing), [conception adaptative](https://m3.material.io/foundations/adaptive-design/overview).

- Grille de 4 px de Tailwind. Espacement entre cartes : `gap-4` ; marges intérieures : `p-4 md:p-6`, `p-6 md:p-10` pour les grandes surfaces.
- Une colonne centrée, `max-w-3xl`, marges latérales `px-4`.
- Deux tailles d'écran : mobile (empilement) et à partir de 768 px (`md:`, colonnes).

## Audit de l'interface (26 novembre 2026)

Relevé sur tous les templates (`crates/server/templates`) avec les règles ci-dessus.

Conforme :

- **Jetons** : aucune couleur, taille de texte ou arrondi de Tailwind hors jetons, aucune valeur arbitraire de style, aucun `style=` en ligne dans les templates.
- **Couleur seule** : un état n'est jamais porté par la couleur seule (enveloppe dépassée, paiement manquant, consentement expiré : le texte l'écrit aussi).
- **Contrastes** : toutes les combinaisons utilisées sont dans le tableau mesuré (texte, discret, erreur, signalement `tertiary`).
- **Mouvement** : `prefers-reduced-motion` est respecté dans `app.css`.

À corriger ou à décider :

- [x] **Deux `hx-on::after-request`** (`assets_page.html`, `asset_page.html`) : du JavaScript dans un attribut, que htmx évalue. Il empêche une CSP stricte (voir [Sécurité](../tech/security.md#écarts-connus)). → Remplacés par `assets/js/app.js` et deux attributs `data-*`.
- [x] **Style du graphique** : `chart.rs` insère un bloc `<style>` dans la page, ce qui empêche aussi une CSP sans `unsafe-inline`. → Règles déplacées dans `app.css`.
- [x] **Prévisions sans graphique** → courbe du scénario attendu et de sa fourchette, avec le même module SVG que le tableau de bord.
- [x] **Pages non vérifiées sur écran réel** → captures à 390 px de large dans Chromium : mise en page correcte ; un défaut corrigé (`select.field` en `appearance: base-select` : le texte collait en haut, `align-items: center` ajouté). Une vérification sur un vrai téléphone reste à faire.

## Audit de conformité à m3.material.io (3 décembre 2026)

Les pages officielles ont été lues (rendues dans Chromium, le site étant construit côté navigateur) et comparées à `app.css` et aux templates. **Pages lues** : boutons (*Specs*, *Guidelines*, *Accessibility*), champs de texte (*Specs*, *Guidelines*), snackbar (*Specs*, *Guidelines*), menus (*Specs*), boîtes de dialogue (*Guidelines*), barre et rail de navigation (*Specs*), indicateurs de progression (*Specs*), couches d'état, conception accessible. **Limite** : les tables de jetons du site sont repliées et les cotes des schémas sont des images, donc seuls les chiffres écrits en texte ont été comparés. **Non audités** : dimensions de la barre et du rail de navigation, échelle des formes, courbes de mouvement, cartes, listes.

Conforme :

- **Couches d'état** : 8 % au survol, 10 % au focus et à l'appui, de la couleur du contenu : les valeurs officielles.
- **Boutons** : cinq styles (plein, tonal, à contour, texte), forme ronde au repos qui se resserre à l'appui (morphing), padding du bouton texte à 12 px.
- **Libellé de champ posé au-dessus** : ce n'est **pas** un écart. Les recommandations des champs admettent un libellé séparé et adjacent, aligné sur le bord du champ, quand il reste visible. La mention « Écart assumé » plus haut ne vaut donc que pour le libellé flottant.
- **Snackbar** : surface inverse, une seule à la fois, placée au-dessus de la barre de navigation (jamais devant), région `aria-live`.
- **Menu d'une liste déroulante** : lignes de 48 px, coins arrondis (menu vertical Expressive).

Écarts à décider :

- [x] **Snackbar seule pour confirmer** : sur le web, M3 juge inaccessible un message qui disparaît seul, sans autre trace. → la snackbar **reste jusqu'à ce qu'on la ferme** (action « Fermer ») : un `<dialog open>` non modal que `<form method="dialog">` ferme sans JavaScript (`partials/snackbar_item.html`). Elle entre avec le ressort rapide, sans disparaître seule.
- [ ] *(mis de côté le 3 décembre 2026)* **Erreurs d'un champ** : M3 affiche un texte d'appui **sous le champ** fautif, avec une icône d'erreur, à la place du texte d'aide. L'application montre un bandeau sous le formulaire, sans désigner le champ ni `aria-invalid`.
- [x] **Champs obligatoires** : seul l'attribut `required` les marquait. → un astérisque après le libellé (`<span aria-hidden="true"> *</span>`, l'attribut `required` reste ce que lisent les lecteurs d'écran) et une note « * Champ obligatoire. » en tête du formulaire. **Limite assumée** : seuls les formulaires de **deux champs ou plus** sont marqués ; dans un formulaire d'un seul champ (une valorisation, un nom), tout est obligatoire et un astérisque n'apprendrait rien.
- [x] **Confirmation d'une suppression** : `hx-confirm` ouvrait la boîte native du navigateur, et sans JavaScript il n'y avait **aucune** confirmation. → une [boîte de dialogue M3 basique](https://m3.material.io/components/dialogs/guidelines) : un `popover` natif (`confirm-dialog`), sans JavaScript, avec le message, « Annuler » et l'action nommée par son verbe, fond voilé, Échap pour fermer. Les 12 suppressions de l'application l'utilisent.
- [x] **Hauteur** : bouton et champ de 48 px. → bouton de **40 px** (petit bouton M3) avec une zone cliquable de 48 px, champ de **56 px**.
- [x] **Padding des boutons** : 24 px. → **16 px** (petit bouton M3 Expressive) ; le bouton texte garde 12 px.
- [x] **Rayon à l'appui** : 12 px. → **8 px** (`sm`), valeur d'un petit bouton M3.
- [x] **État désactivé** : opacité 0,6. → contenu `on-surface` à 38 % et conteneur `on-surface` à 10 %, sans fond pour les boutons à contour et texte (le contour s'estompe) ; le curseur d'attente reste, c'est surtout un état « envoi en cours ».
- [x] **Jauge d'enveloppe** : `meter` de 8 px. → **4 px**, l'épaisseur par défaut de l'indicateur de progression linéaire de M3. M3 le destine à l'avancement d'un processus, pas à une proportion de budget : la jauge n'a pas de composant propre, et la couleur ne porte jamais seule l'état (le texte l'écrit).
- [x] **Boutons répétés** : M3 déconseille d'en multiplier. La liste des opérations portait, sur chaque ligne, « Classer » et « Supprimer » : jusqu'à 400 boutons pour 200 lignes. → un seul bouton « Actions » par ligne, qui déplie la catégorie et la suppression (`<details>`, sans JavaScript) ; la catégorie courante s'affiche sur la ligne.
- [x] **Symbole monétaire** : écrit dans le libellé (« Montant (€) »). M3 prévoit un texte en préfixe dans le champ, mais comme possibilité (« peut contenir »), pas comme règle : **pas un écart**. Le libellé porte l'unité, ce qui évite un champ à deux parties.
