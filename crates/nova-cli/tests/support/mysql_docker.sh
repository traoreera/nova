#!/bin/sh
# Exécute `bases_de_donnees::mysql_contre_un_vrai_serveur` contre un MySQL 8.4 puis
# un MariaDB 11 jetables sous Docker (images publiques `mysql:8.4` et `mariadb:11`,
# téléchargées au premier lancement). À lancer depuis la racine du dépôt :
#
#     sh crates/nova-cli/tests/support/mysql_docker.sh
#
# Les conteneurs (`nova-test-mysql-<pid>`, `nova-test-mariadb-<pid>`) sont liés à
# 127.0.0.1 sur un port libre et supprimés à la fin, même en cas d'échec ; aucun
# autre conteneur n'est touché. Utilisateur `nova` / mot de passe `nova` / base `app`.
set -eu

lancer() {
    nom="$1"
    image="$2"
    racine="$3"
    conteneur="nova-test-$nom-$$"
    port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
    docker run -d --name "$conteneur" -p "127.0.0.1:$port:3306" \
        -e "${racine}_ROOT_PASSWORD=rootpw" -e "${racine}_DATABASE=app" \
        -e "${racine}_USER=nova" -e "${racine}_PASSWORD=nova" "$image" >/dev/null
    trap 'docker rm -f "$conteneur" >/dev/null 2>&1' EXIT
    echo "== $image sur 127.0.0.1:$port"
    pret=0
    for _ in $(seq 1 90); do
        if docker exec "$conteneur" sh -c 'exec "$(command -v mariadb || command -v mysql)" -h127.0.0.1 -unova -pnova app -e "SELECT 1"' >/dev/null 2>&1; then
            pret=1
            break
        fi
        sleep 2
    done
    if [ "$pret" != 1 ]; then
        echo "le serveur $image ne répond pas" >&2
        docker logs "$conteneur" 2>&1 | tail -20 >&2
        return 1
    fi
    NOVA_TEST_MYSQL_HOST=127.0.0.1 NOVA_TEST_MYSQL_PORT="$port" \
        NOVA_TEST_MYSQL_USER=nova NOVA_TEST_MYSQL_PASSWORD=nova NOVA_TEST_MYSQL_DB=app \
        cargo test -p nova-cli --test bases_de_donnees mysql_contre_un_vrai_serveur -- --nocapture
    docker rm -f "$conteneur" >/dev/null 2>&1
    trap - EXIT
}

lancer mysql mysql:8.4 MYSQL
lancer mariadb mariadb:11 MARIADB
