# Les règles de vote de Votor

Chaque règle a un numéro, `R1` à `R21`. Le même numéro est écrit à côté du code dans [specs/Spec.antt](specs/Spec.antt). Les différences entre Agave et le white paper ont un numéro `D`.

**État au 19 décembre 2026 : les trois théorèmes du garde-fou sont prouvés avec AnTT, pour les règles écrites dans `specs/`.** Ils tiennent aussi après une coupure de courant, si on attend le disque avant d'envoyer (`specs/Crash.antt`). **Le programme de `core/` est testé, pas prouvé** (étape 4). Le contrôle a été fait sur un Mac ; les auteurs d'AnTT ne garantissent les résultats que sur Linux x86-64.

## Sources

| Nom court | Source |
|---|---|
| EH, VH, EV, VU, ST | `agave-votor` 4.3.2 : `src/event_handler.rs`, `src/vote_history.rs`, `src/event.rs`, `src/voting_utils.rs`, `src/vote_history_storage.rs`. Le numéro qui suit est la ligne |
| Runtime | `runtime/src/leader_schedule_utils.rs` d'Agave, au commit `a2033000` dont vient la version 4.3.2 |
| WP | White paper Alpenglow v1.1, 22 juillet 2025. « Alg. 1, l. 6 » : algorithme 1, ligne 6 |
| SIMD | SIMD-0326, partie « Voting ». Il résume et renvoie au white paper pour le détail |

Quand Agave et le white paper diffèrent, la spécification suit **Agave**, car c'est à lui qu'on comparera notre programme.

## Quelques mots

- **Slot** : un tour, où un validateur (le leader) peut proposer un bloc.
- **Fenêtre** : 4 slots de suite, avec le même leader.
- **Certificat** : la preuve qu'assez de validateurs ont voté la même chose.
- **Racine** : le dernier slot réglé pour toujours. On oublie ce qui est avant.
- **Vote de secours** : `notar_fallback` ou `skip_fallback`, un second vote qui débloque la situation.

## Les bases

| N° | Règle | Agave | Autres sources |
|---|---|---|---|
| R1 | Il y a cinq votes : `notarize` (je valide ce bloc), `skip` (je passe ce slot), `finalize` (ce slot est définitif), et les deux votes de secours | VH `add_vote` 200 | WP déf. 11, table 5 ; SIMD |
| R2 | Le cœur du vote réagit à des événements. Il ne regarde ni le réseau ni l'heure | EV `VotorEvent` ; EH `handle_event` 268 | WP Alg. 1, déf. 15 à 17 |
| R3 | On garde en mémoire ses votes, les blocs certifiés, les parents prêts et la racine | VH `VoteHistory` 44 | WP déf. 18 |
| R4 | Les slots vont par fenêtres de 4 : 0 à 3, 4 à 7, etc. | Runtime `first_of_consecutive_leader_slots` 73, `last_of_consecutive_leader_slots` 80 | WP Alg. 2, l. 1-2 (sans fixer 4) |
| R5 | Un vote est d'abord noté, puis écrit sur le disque, puis envoyé | VU `insert_vote_and_create_bls_message` 286 ; EH `event_loop` 116 | D10 |

## Quand voter

| N° | Règle | Agave | White paper |
|---|---|---|---|
| R6 | **Finalize** : le bloc a un certificat de notarization, on a voté `notarize` pour ce bloc précis, on n'a pas déjà voté `finalize`, et on n'a ni `skip` ni vote de secours dans ce slot | EH `try_final` 851 ; VH `bad_window` 177 | Alg. 2, l. 18-21 ; D7 |
| R7 | **Notarize** : on n'a voté ni `notarize` ni `skip` dans ce slot, et le parent convient. Premier slot d'une fenêtre : ce parent est « prêt ». Autres slots : le parent est dans le slot juste avant, et on a voté `notarize` pour lui. Puis on essaie tout de suite R6 | EH `try_notar` 763 | Alg. 2, l. 7-17 ; D1, D8 |
| R8 | Les blocs en attente sont réessayés, du plus petit slot au plus grand | EH `check_pending_blocks` 818 | Alg. 2, l. 28-30 ; D5 |
| R9 | **Skip** : on passe tous les slots de la fenêtre où l'on n'a pas encore voté, à partir de la racine | EH `try_skip_window` 882 | Alg. 2, l. 22-27 ; D6, D9 |

## Que faire à chaque événement

| N° | Événement | Réaction | Agave | White paper |
|---|---|---|---|---|
| R10 | Tout slot au niveau de la racine ou avant | Ignoré. `standstill` n'est ignoré que strictement avant la racine | EV `should_ignore` 82 ; EH 183 | D6 |
| R11 | `replayed` : un bloc a été exécuté et il est valide | Essayer R7. Si ça marche, R8. Sinon, si on n'a pas voté dans ce slot, mettre le bloc en attente | EH 279 | Alg. 1, l. 1-5 ; D5 |
| R12 | `notarized` : un bloc a son certificat | Le noter, puis essayer R6 | EH 351 | Alg. 1, l. 9-11 |
| R13 | `parent_ready` : on peut construire sur ce parent | Le noter, puis R8 | EH `handle_parent_ready_event` 226 | Alg. 1, l. 12-15 ; D2 |
| R14 | `timeout` : le temps du slot est fini | Si on n'a pas voté dans ce slot, R9 | EH 401 | Alg. 1, l. 6-8 |
| R15 | `leader_timeout` : aucun signe du leader | Comme R14, sauf si un premier morceau du bloc est arrivé (`first_shred`) | EH 366 et 392 | D3 |
| R16 | `safe_to_notar` : un vote de secours pour ce bloc est sans danger | R9, puis `notar_fallback`, sauf si on a voté `finalize` ou déjà ce même vote | EH 424 | Alg. 1, l. 16-20 ; D4 |
| R17 | `safe_to_skip` : un skip de secours est sans danger | R9, puis `skip_fallback`, sauf si on a voté `finalize` ou déjà ce même vote | EH 447 | Alg. 1, l. 21-25 ; D4 |
| R18 | `standstill` : plus rien n'est finalisé depuis un moment | Renvoyer ses votes des slots après le dernier slot final. Aucun vote nouveau | EH 533, `refresh_votes` 911 ; VH `votes_cast_since` 163 | Section 3.3, « Standstill » |
| R19 | `rooted` : la racine avance | Oublier ce qui est avant. Le disque n'est réécrit qu'au prochain vote | VH `set_root` 293 ; `src/root_utils.rs` `set_root` 39 ; EH 667 et 947 | D6 |
| R20 | `restart` : le programme redémarre | Repartir des votes écrits sur le disque ; les blocs en attente sont perdus | VH `restore` 318 ; EH `handle_set_identity` 667 | D10 |
| R21 | Départ | Le bloc de genèse compte comme voté et certifié, mais son vote n'est pas envoyé | VH `initialize_genesis` 104 | Absent |

## Les différences entre Agave et le white paper

| N° | Agave 4.3.2 | White paper v1.1 | Effet |
|---|---|---|---|
| D1 | Le slot 1 suit aussi la règle « premier slot » (EH 775) | Seulement le premier slot de la fenêtre | Nécessaire, car le slot 0 est la genèse |
| D2 | Un parent peut être noté prêt au milieu d'une fenêtre, si on rejoint le réseau en cours de route (EH `add_missing_parent_ready` 620) | Uniquement pour le premier slot (déf. 15) | Lance les minuteries du reste de la fenêtre. Voir la remarque plus bas |
| D3 | Un minuteur en plus, pour un leader en panne (EH 392) | Évoqué comme optimisation possible (après la déf. 17), sans règle | On peut passer la fenêtre plus tôt |
| D4 | Un vote de secours n'est envoyé qu'une fois par bloc, ou par slot (EH 430 et 450) | L'algorithme 1 n'a pas ce contrôle | Pas de répétition |
| D5 | Plusieurs blocs peuvent attendre dans un même slot (EH 57 et 319) | Un seul, le dernier remplace l'autre (Alg. 1, l. 5) | Agave peut voter là où l'algorithme a oublié un bloc |
| D6 | Il y a une racine : événements anciens ignorés, votes anciens oubliés, skip à partir de la racine | Aucune racine dans l'algorithme de vote ; skip de toute la fenêtre | Mémoire limitée |
| D7 | Refuse un second `finalize` dans le même slot (EH 858) | `tryFinal` ne teste pas `ItsOver` (Alg. 2, l. 19) | Pas de répétition |
| D8 | Vérifie que le parent est bien dans le slot juste avant (EH 784) | Compris dans `state[s−1]` (Alg. 2, l. 11) | Aucun, même règle |
| D9 | Un skip n'efface pas les blocs en attente (EH 882) | Il les efface (Alg. 2, l. 27) | Aucun sur les votes : R7 les refuse ensuite |
| D10 | Votes écrits sur le disque et relus au redémarrage (VU 286, VH 318) | Le vote ne parle pas de disque | Indispensable pour ne pas se contredire après un redémarrage |
| D11 | Délai de base de 400 ms, pour une hypothèse réseau Δ de 250 ms (`src/common.rs`) | Suggère 3 Δ, soit 750 ms avec ce Δ (section 2.6) | Hors de cette étape : les minuteries arrivent comme des événements |

Le SIMD ne contredit ni l'un ni l'autre sur ces points : il n'entre pas dans ce détail.

**Remarque sur D2.** Un commentaire d'Agave (EH 598 à 619) dit qu'un nœud qui rejoint au slot 9 votera tout de suite `notarize` pour ce slot. D'après ma lecture du code, ce n'est pas le cas : `try_notar` ne regarde les parents prêts que pour un premier slot, et 9 n'en est pas un. Le nœud passera plutôt par le `timeout`. La spécification suit le code, pas le commentaire. La comparaison avec le vrai Agave va dans ce sens : 2 992 parents trouvés prêts ainsi, sans différence de vote.

## Le garde-fou

Les énoncés sont dans [specs/Guard.antt](specs/Guard.antt). Ils portent sur **tous** les votes envoyés depuis le départ, pour n'importe quelle suite d'événements, y compris des redémarrages :

1. Jamais deux `notarize` pour deux blocs différents du même slot (WP lemme 20).
2. Jamais `notarize` et `skip` dans le même slot (WP lemme 20).
3. Jamais `finalize` avec un `skip` ou un vote de secours dans le même slot, quel que soit l'ordre. Le lemme 22 du WP couvre les votes de secours ; pour le `skip`, voir Alg. 2, l. 19.

Chacun est aussi écrit une seconde fois avec le redémarrage bien visible.

Les preuves sont dans [proofs/](proofs/Guard.antt), environ 650 lignes. L'idée, en deux phrases : les votes oubliés sont tous avant la racine, et on ne vote plus jamais avant la racine. Pour les autres slots, l'historique est complet, donc les tests faits avant chaque vote voient tout ce qu'il faut voir.

## Après une coupure de courant

Les règles ci-dessus croient le disque sur parole. Un vrai disque peut perdre ses dernières écritures si le courant est coupé. [specs/Crash.antt](specs/Crash.antt) ajoute donc trois règles autour du vote :

1. Les votes attendent que le disque confirme avoir écrit leur trace. Alors seulement, ils partent.
2. Après une coupure, on repart de ce que le disque contient : la dernière trace confirmée, ou une plus récente.
3. Si aucune trace n'est lisible, on se tait. Un humain peut faire repartir le validateur à un slot **plus récent que tous ceux où il a voté**. Aucun programme ne peut vérifier ce choix.

Deux théorèmes, prouvés dans [proofs/Crash.antt](proofs/Crash.antt) :

- `crash-safe` : les trois promesses du garde-fou tiennent pour toute suite d'événements, d'arrêts, de coupures et de traces perdues.
- `same-votes` : sans panne, cette version prudente envoie exactement les mêmes votes que les règles d'origine.

[specs/CrashExamples.antt](specs/CrashExamples.antt) montre, calcul à l'appui, que les deux raccourcis sont dangereux **dans ces règles** : envoyer avant la confirmation du disque, et repartir de zéro après une trace perdue.

Ce que ces preuves supposent : une trace est écrite en entier ou pas du tout (le programme la protège par une somme de contrôle), un disque qui dit « c'est écrit » dit vrai, et une trace confirmée reste lisible ou est déclarée perdue.

## Limites

Ce que la spécification suppose ou laisse de côté :

- **Le disque, dans `specs/Spec.antt`, est fiable.** Agave n'attend pas que le disque ait vraiment tout écrit (ST 195). C'est un choix assumé : leur commentaire dit que l'attente coûte en performance. `specs/Crash.antt` traite ce cas.
- **Le fichier des votes est lisible.** Si la lecture échoue lors d'un changement d'identité, Agave repart d'un historique vide (EH 680 à 682), tout en restant limité par la racine de ses banques. `specs/Crash.antt` choisit le silence.
- **Un redémarrage arrive entre deux événements,** pas au milieu d'un événement.
- **Le validateur peut toujours voter.** Agave a des cas où il note un vote sans l'envoyer ni l'écrire (VU 293 à 297).
- **Une seule identité.** L'événement `SetIdentity` d'Agave est absent.
- **L'extérieur décide de quatre choses :** quand un parent est prêt, quand un vote de secours est sans danger (WP déf. 16), quand la racine avance, quand un délai est passé. `rooted` remplace le calcul fait par Agave sur `Finalized`.
- **Événements d'Agave sans effet sur les votes, absents ici :** `BlockNotarFallback` et `ProduceWindow`. Le vote `genesis` l'est aussi : il ne sert qu'à la migration.
- **Le programme ignore les slots à plus de 100 000 de la racine** (environ 11 heures), pour limiter la mémoire. Ni les règles ni Agave n'ont cette limite. Ne pas voter est toujours sans danger.
- **Les nombres n'ont pas de limite,** alors que les slots d'Agave tiennent sur 64 bits. Un identifiant de bloc est vu comme un nombre.

## Ce qui a été contrôlé

| Contrôle | Résultat |
|---|---|
| Lecture par AnTT sur Mac (Rattle `3237c149`) | Acceptée : 103 déclarations, 0 refus. Quatre fautes mises exprès dans des copies ont bien été refusées |
| Lecture par AnTT sur Linux x86-64 | **Pas faite** |
| Preuve des trois théorèmes, et des mêmes avec redémarrage | **Faite**, acceptée par AnTT sur Mac, avec les deux théorèmes sur les coupures : 106 déclarations, 0 refus, aucun trou, aucun axiome signalé |
| Chaque règle retirée compte-t-elle vraiment ? | Cinq règles retirées une par une, dans des copies : la preuve est refusée à chaque fois, et un scénario calculé par AnTT envoie bien des votes contradictoires. Les règles : sauvegarde sur disque, deux tests sur la racine, pas de `skip-fallback` après `finalize`, pas de `finalize` après `skip-fallback` |
| Exemples de [specs/Examples.antt](specs/Examples.antt) | Calculés et acceptés par AnTT |
| Brouillon en Python : les règles et le code d'Agave recopiés à la main, puis comparés | 33 077 suites d'événements au hasard, 0 différence, 0 vote contradictoire. Les 8 exemples donnent les votes attendus |

| **Vrai Agave 4.3.2 contre le programme de `core/`** | 117 600 scénarios au hasard, 0 différence. Détails et réserves : [compare/README.md](compare/README.md) |
| Programme contre une recopie ligne à ligne de `specs/Spec.antt` | 100 000 scénarios, 6 millions d'événements, 0 différence |
| Coupures de courant simulées, à n'importe quel octet du fichier | Environ 770 coupures, dont 86 en pleine écriture : aucun vote contradictoire |
| Fichier abîmé | Un octet abîmé dans une ancienne trace : il refuse de voter. Dans la toute dernière trace : **il ne peut pas le distinguer d'une coupure** |
| 14 sabotages du programme | 13 repérés par les tests. Le 14e, ne plus attendre le disque, ne se voit pas sans couper vraiment le courant |

Le brouillon Python n'est **pas une preuve** et n'exécute ni le vrai Agave ni les fichiers AnTT. Il sert à repérer tôt une règle mal comprise. Sans la sauvegarde sur disque, il trouve bien des votes contradictoires (3 155 suites), donc il sait les voir.

Pour refaire le contrôle, avec le dépôt `rattle` à côté de ce dossier et AnTT construit :

```bash
../rattle/antt/target/release/antt check proofs
```

Cette commande contrôle aussi `specs/`.

Le code d'`agave-votor` est sous licence Apache 2.0 ; les règles de `specs/` en sont tirées.
