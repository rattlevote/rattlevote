# Comparaison avec le vrai Agave

Mesuré le 19 décembre 2026 sur un MacBook (Apple M3 Pro), avec `agave-votor` 4.3.2. Rien n'est encore mesuré sur un serveur Linux.

## Mêmes votes ?

[diff.rs](diff.rs) envoie les mêmes événements au vrai `handle_event` d'Agave et à notre programme, puis compare les votes un par un.

| | Sans racine | Avec racine |
|---|---|---|
| Scénarios | 112 000 | 5 600 |
| Différences | **0** | **0** |

En tout : 117 600 scénarios, 4 992 779 événements, 2 073 697 votes, 245 126 redémarrages, 13 931 avancées de racine. Un échec affiche sa graine, pour le rejouer. Deux règles cassées exprès dans notre programme ont bien été repérées.

À savoir :

- Agave calcule lui-même quand la racine avance et quand un parent manquant devient prêt. Notre programme reçoit ces deux faits de l'extérieur : le test les lit chez Agave et les lui donne.
- Les redémarrages sont propres : on compare la relecture des votes, pas les coupures de courant.
- Les événements sont tirés au hasard sur 14 slots, pas tirés du vrai réseau.

## Coût d'un vote écrit sur le disque

Temps médian, trois passages de 60 mesures. « Attendre » veut dire : ne pas envoyer le vote avant que le disque confirme.

| Slots pas encore réglés | Agave, sans attendre (le vrai Agave) | Nous, sans attendre | Agave, si on le faisait attendre | Nous, en attendant (notre choix) | Octets, Agave | Octets, nous |
|---|---|---|---|---|---|---|
| 4 | 172 à 203 µs | 4 à 5 µs | 3,1 à 4,0 ms | 2,6 à 3,0 ms | 579 | 53 |
| 32 | 209 à 327 µs | 2 à 6 µs | 4,0 ms | 2,5 à 3,0 ms | 2 175 | 53 |
| 256 | 277 à 486 µs | 3 à 6 µs | 4,0 ms | 1,7 à 3,0 ms | 14 943 | 53 |
| 2 000 | 717 à 863 µs | 3 à 5 µs | 3,9 à 4,9 ms | 2,9 à 3,0 ms | 114 351 | 53 |

Agave réécrit et signe tout son historique à chaque vote. Nous ajoutons 53 octets pour un `notarize`, et réécrivons le fichier quand il dépasse 1 Mo.

**À lire honnêtement :**

- À travail égal, nous écrivons beaucoup moins et plus vite.
- **Mais notre version prudente est plus lente que le vrai Agave sur ce Mac**, car elle attend le disque : environ 3 ms contre 0,2 ms. C'est le prix de la sécurité après une coupure. Un slot dure 400 ms.
- Agave signe son fichier avec la clé du validateur. Notre journal n'a qu'une somme de contrôle : elle voit les accidents, pas une modification volontaire. Une partie de notre avance vient de là.

## Décider

Tenir le compte d'un slot sans problème (200 000 slots, racine 32 slots derrière) : environ 0,8 µs pour `VoteHistory` d'Agave, 0,1 µs pour notre programme. C'est huit fois moins, mais **cela ne se verra pas en vrai** : réseau, signatures et disque coûtent bien plus.

## Refaire la comparaison

`sh compare/prepare.sh <dossier>` prépare la copie d'Agave et dit quelle commande lancer. `RUNS`, `ROOT_RUNS` et `FROM` règlent le nombre de scénarios et la première graine. Les mesures sont les tests `cost_of_…`, à lancer avec `--ignored`, les vérifications de débogage éteintes (`CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=false CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=false`).

Sur Mac, il faut aussi : `LIBCLANG_PATH=/Library/Developer/CommandLineTools/usr/lib` et `DYLD_FALLBACK_LIBRARY_PATH=/Library/Developer/CommandLineTools/usr/lib:/usr/lib`.
