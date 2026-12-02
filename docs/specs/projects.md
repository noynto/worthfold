# Projets financiers

Un **projet** est un gain ou une dépense que l'on envisage, avec une échéance. Les projets sont **classés par priorité** et confrontés au [prévisionnel](forecast.md) : l'application dit si une dépense est faisable, à quelle date elle le deviendrait, et combien mettre de côté chaque mois pour la tenir. La page est `/projects` (Réglages → Projets).

## Un projet

| Champ | Sens |
|---|---|
| Nom | Obligatoire (« Voyage au Japon », « Chaudière », « Prime de fin d'année ») |
| Sens et montant | Dépense ou gain ; le montant saisi est positif, strictement. En base, le montant est signé (négatif pour une dépense) |
| Échéance | La date où l'argent sort ou entre. Une échéance déjà passée compte dans le mois en cours |
| Statut | **Idée**, **Décidé**, **Fait**, **Abandonné** |
| Certitude | **Certain**, **Probable**, **Incertain** : à quel point la dépense aura lieu, ou le gain arrivera |
| Priorité | Un **rang** : 1 est le plus prioritaire, deux projets n'ont jamais le même rang. Un projet neuf passe en dernier ; « Monter » et « Descendre » l'échangent avec son voisin. Supprimer un projet referme l'ordre |

Un projet est en euros, comme le reste de l'application. Il n'est rattaché à aucun compte : il pèse sur la trésorerie des comptes courants.

### Les statuts

- **Idée** : évaluée (faisable ou non), mais **jamais comptée** dans les prévisions.
- **Décidé** : compté dans les prévisions, à son échéance.
- **Fait** : l'opération est dans les relevés, donc déjà dans le solde ; le projet n'est plus compté. Le passage à « Fait » se fait à la main : c'est le statut qu'on enregistre, indépendamment de la jauge.
- **Abandonné** : ni compté ni évalué.

## Les opérations rattachées et la jauge

Un projet regroupe souvent **plusieurs dépenses** (billets, hôtel, activités) : c'est **toi** qui rattaches les opérations à un projet, l'application ne devine rien. Sur la page, deux sections repliées par projet :

- **Rattacher des opérations** : les opérations qu'aucun projet n'a encore (les 200 plus récentes, dont les 30 plus récentes du bon sens par projet), avec une case à cocher chacune, puis « Rattacher les opérations cochées » ;
- **Opérations rattachées** : la liste, avec « Détacher » pour chacune.

Règles :

- une opération ne sert **qu'un projet** ; la rattacher à un autre est refusé tant qu'on ne l'a pas détachée ;
- elle doit aller **dans le sens du projet** (une sortie pour une dépense, une entrée pour un gain) et être dans la même devise ;
- les opérations **en attente** de la banque n'ont pas d'identité stable : elles ne se rattachent qu'une fois comptabilisées ;
- supprimer le projet, ou le compte dont vient l'opération, défait le rattachement. Rien d'autre n'est modifié : les opérations restent ce qu'elles sont.

La **jauge** montre la part déjà faite : « 1 400,00 € dépensés sur 6 000,00 € (23 %) · Reste 4 600,00 € ». Pour une dépense, c'est la somme des opérations rattachées (un remboursement rattaché vient en déduction, sans passer sous zéro) ; pour un gain, la somme des entrées. Au-delà du montant, la jauge reste pleine et le texte dit « Dépassé de … » ; à égalité, « Atteint ».

Cette part est **déjà dans le solde** : elle sort de ce qu'il reste à compter. Les [prévisions](forecast.md) et la faisabilité ne comptent que le **reste** (`service::projects::remaining`), à l'échéance du projet. Un projet entièrement couvert ou dépassé n'est plus compté ni jugé. Le montant enregistré du projet ne change jamais : le reste est un calcul de lecture, et détacher une opération le remonte aussitôt.

## La faisabilité d'une dépense

Une fonction pure (`service::projects::assess`) juge chaque dépense **idée ou décidée**, dans l'ordre de priorité. Elle part du prévisionnel **sans projets**, dans le **scénario prudent**, et retranche cumulativement :

- la dépense elle-même, à son échéance ;
- les dépenses des projets **plus prioritaires** (idées comprises : « si je fais tout dans cet ordre ») ;
- les gains des projets plus prioritaires, **seulement s'ils sont décidés et certains**.

Le **point le plus bas** du solde, de l'échéance à la fin de l'horizon (12 mois), est comparé au niveau à tenir : le **matelas** (fixé, sinon évalué, voir [Budget](budget.md)), ou zéro sans matelas.

| Verdict | Condition |
|---|---|
| **Faisable** | le point le plus bas reste au moins au niveau du matelas |
| **Juste** | il reste positif mais entame le matelas |
| **Non faisable** | il passe à découvert |

Quand la dépense n'est pas faisable, la page ajoute :

- **ce qu'il faudrait mettre de côté par mois**, d'ici l'échéance, pour combler le manque (arrondi au centime supérieur ; une échéance dans le mois en cours compte pour un mois) ;
- **le premier mois où elle deviendrait faisable** si on la décalait, ou le constat qu'aucun mois de l'horizon ne convient.

Ne se jugent pas : un **gain** (il n'y a rien à financer), un projet **fait** ou **abandonné**. Une échéance **au-delà de l'horizon** est signalée « Trop loin pour être jugé ».

Quand le prévisionnel prudent est **déjà sous le niveau sans ce projet** (à cause des échéances, ou des projets plus prioritaires), la page le dit : le manque affiché ne vient pas que de ce projet.

La faisabilité se juge sur le solde des comptes courants, pas sur le patrimoine : elle ne dit pas si l'on pourrait vendre un actif ou emprunter.

## Les projets dans les prévisions

La page [Prévisions](forecast.md) propose « Avec les projets » (`/forecast?projets=1`) : les projets **décidés** sont ajoutés au solde et au patrimoine projetés, à partir du mois de leur échéance (fonction pure `service::projects::apply`). Par défaut, les prévisions n'en tiennent pas compte, pour ne pas changer des chiffres que l'on connaît.

| Scénario | Dépenses décidées | Gains décidés |
|---|---|---|
| **Prudent** | toutes | certains seulement |
| **Attendu** | toutes | certains et probables |
| **Favorable** | toutes sauf les incertaines | tous |

Les idées, les projets faits et les projets abandonnés ne sont jamais ajoutés ; un projet décidé n'est ajouté que pour son **reste** (voir la jauge). Le patrimoine net suit le solde : un projet est traité comme un flux de trésorerie, sans contrepartie (voir les limites).

## Limites

- **Le rattachement est manuel** : tant que tu n'as pas rattaché les opérations d'un projet, il est compté en entier. Un projet décidé dont l'échéance est passée reste compté dans le mois en cours (pour ce qu'il reste) jusqu'à ce qu'on le passe à « Fait », ou qu'on y rattache de quoi le couvrir.
- Le **reste** est compté à l'échéance du projet, même quand une partie a été dépensée plus tôt ou plus tard.
- **Une seule échéance** par projet : pas d'acomptes ni d'étalement.
- **Pas de contrepartie** : une dépense qui crée de la valeur (travaux, achat) fait baisser le patrimoine projeté de tout son montant, sans que l'actif correspondant n'apparaisse. Un projet financé par un prêt non plus n'est pas modélisé : saisir le prêt dans [Prêts](loans.md).
- **Pas de lien avec un livret** : un projet n'est pas un objectif d'épargne rattaché à un livret.
- Tout est en euros.

## Où c'est dans le code

`project` (domaine : `Project`, statuts, certitudes, `ProjectProvider`), `service::projects` (`apply`, `assess`), cas d'usage `SaveProject`, `DeleteProject`, `MoveProject`, `ReadProjects` (qui lit le prévisionnel et les opérations pour juger), `LinkProjectTransactions` et `UnlinkProjectTransaction` et `ReadForecast` (avec `with_projects`), tables `projects` et `project_transactions` (migrations `0007` et `0008`).
