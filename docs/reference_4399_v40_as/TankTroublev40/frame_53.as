// Source: 4399_TankTroublev40.swf (SHA-256: beb18e24794449ac...)
// Main Timeline Frame 53

// --- DoAction #1 ---
function createMaze(xsize, ysize) {
    tempmaze = new Array((xsize + 1));
    _reg2 = 0;
L_00042:
    if ((_reg2 < tempmaze.length)) {
        tempmaze[_reg2] = new Array((ysize + 1));
        _reg2 = (_reg2 + 1);
        goto L_00042;
    }
    _reg2 = 0;
L_00127:
    if ((_reg2 < tempmaze.length)) {
        _reg1 = 0;
    L_00165:
        if ((_reg1 < tempmaze[_reg2].length)) {
            tempmaze[_reg2][_reg1] = random(4);
            _reg1 = (_reg1 + 1);
            goto L_00165;
        }
        _reg2 = (_reg2 + 1);
        goto L_00127;
    }
    maze = new Array(xsize);
    _reg2 = 0;
L_00281:
    if ((_reg2 < maze.length)) {
        maze[_reg2] = new Array(ysize);
        _reg2 = (_reg2 + 1);
        goto L_00281;
    }
    _reg2 = 0;
L_00357:
    if ((_reg2 < maze.length)) {
        _reg1 = 0;
    L_00395:
        if ((_reg1 < maze[_reg2].length)) {
            _reg3 = ((tempmaze[_reg2][(_reg1 + 1)] == 2) || (tempmaze[(_reg2 + 1)][(_reg1 + 1)] == 0));
            _reg4 = ((tempmaze[_reg2][_reg1] == 1) || (tempmaze[_reg2][(_reg1 + 1)] == 3));
            maze[_reg2][_reg1] = new Array(1, (!(_reg3) ? 0 : 1), (!(_reg4) ? 0 : 1));
            _reg1 = (_reg1 + 1);
            goto L_00395;
        }
        _reg2 = (_reg2 + 1);
        goto L_00357;
    }
    return maze;
}
function calcReachable(maze, startx, starty) {
    _root.reachableIndex = new Array(maze.length);
    _reg6 = 0;
L_00041:
    if ((_reg6 < maze.length)) {
        _root.reachableIndex[_reg6] = new Array(maze[_reg6].length);
        _reg6 = (_reg6 + 1);
        goto L_00041;
    }
    _reg4 = new Array();
    _reg7 = new Array();
    _reg5 = new Array();
    _reg5.push({x: startx, y: starty});
L_00201:
    if ((_reg5.length > 0)) {
        _reg2 = _reg5.pop();
        reachableIndex[_reg2.x][_reg2.y] = _reg7.length;
        _reg7.push(_reg2);
        _reg4[(_reg2.x + (_reg2.y * maze.length))] = true;
        if (((maze[_reg2.x][_reg2.y][2] == 0) && (_reg2.x > 0))) {
            if ((_reg4[((_reg2.x - 1) + (_reg2.y * maze.length))] == undefined)) {
                _reg4[((_reg2.x - 1) + (_reg2.y * maze.length))] = true;
                _reg5.push({x: (_reg2.x - 1), y: _reg2.y});
            }
        }
        if (((maze[(_reg2.x + 1)][_reg2.y][2] == 0) && (_reg2.x < (maze.length - 1)))) {
            if ((_reg4[((_reg2.x + 1) + (_reg2.y * maze.length))] == undefined)) {
                _reg4[((_reg2.x + 1) + (_reg2.y * maze.length))] = true;
                _reg5.push({x: (_reg2.x + 1), y: _reg2.y});
            }
        }
        if (((maze[_reg2.x][(_reg2.y - 1)][1] == 0) && (_reg2.y > 0))) {
            if ((_reg4[(_reg2.x + ((_reg2.y - 1) * maze.length))] == undefined)) {
                _reg4[(_reg2.x + ((_reg2.y - 1) * maze.length))] = true;
                _reg5.push({x: _reg2.x, y: (_reg2.y - 1)});
            }
        }
        if (((maze[_reg2.x][_reg2.y][1] == 0) && (_reg2.y < (maze[_reg2.x].length - 1)))) {
            if ((_reg4[(_reg2.x + ((_reg2.y + 1) * maze.length))] == undefined)) {
                _reg4[(_reg2.x + ((_reg2.y + 1) * maze.length))] = true;
                _reg5.push({x: _reg2.x, y: (_reg2.y + 1)});
            }
        }
        goto L_00201;
    }
    return _reg7;
}
function findDeadEnds(maze, reachable) {
    _reg2 = new Array(maze.length);
    _reg6 = 0;
L_00041:
    if ((_reg6 < _reg2.length)) {
        _reg2[_reg6] = new Array(maze[_reg6].length);
        _reg6 = (_reg6 + 1);
        goto L_00041;
    }
    _reg8 = new Array();
    _reg6 = 0;
L_00141:
    if ((_reg6 < reachable.length)) {
        _reg8.push(reachable[_reg6]);
        _reg2[reachable[_reg6].x][reachable[_reg6].y] = 0;
        _reg6 = (_reg6 + 1);
        goto L_00141;
    }
L_00240:
    if ((_reg8.length > 0)) {
        _reg1 = _reg8.pop();
        if (_reg2[_reg1.x][_reg1.y]) {
            goto L_00240;
        }
        _reg7 = undefined;
        _reg5 = 0;
        _reg4 = MAXDEADENDPENALTY;
        if ((((maze[_reg1.x][_reg1.y][2] == 0) && (_reg1.x > 0)) && !(_reg2[(_reg1.x - 1)][_reg1.y]))) {
            _reg7 = {x: (_reg1.x - 1), y: _reg1.y};
            _reg5 = (_reg5 + 1);
        } else {
            if (((maze[_reg1.x][_reg1.y][2] == 0) && (_reg1.x > 0))) {
                _reg4 = Math.max(1, Math.min((_reg2[(_reg1.x - 1)][_reg1.y] - 1), _reg4));
            }
        }
        if ((((maze[(_reg1.x + 1)][_reg1.y][2] == 0) && (_reg1.x < (maze.length - 1))) && !(_reg2[(_reg1.x + 1)][_reg1.y]))) {
            _reg7 = {x: (_reg1.x + 1), y: _reg1.y};
            _reg5 = (_reg5 + 1);
        } else {
            if (((maze[(_reg1.x + 1)][_reg1.y][2] == 0) && (_reg1.x < (maze.length - 1)))) {
                _reg4 = Math.max(1, Math.min((_reg2[(_reg1.x + 1)][_reg1.y] - 1), _reg4));
            }
        }
        if ((((maze[_reg1.x][(_reg1.y - 1)][1] == 0) && (_reg1.y > 0)) && !(_reg2[_reg1.x][(_reg1.y - 1)]))) {
            _reg7 = {x: _reg1.x, y: (_reg1.y - 1)};
            _reg5 = (_reg5 + 1);
        } else {
            if (((maze[_reg1.x][(_reg1.y - 1)][1] == 0) && (_reg1.y > 0))) {
                _reg4 = Math.max(1, Math.min((_reg2[_reg1.x][(_reg1.y - 1)] - 1), _reg4));
            }
        }
        if ((((maze[_reg1.x][_reg1.y][1] == 0) && (_reg1.y < (maze[_reg1.x].length - 1))) && !(_reg2[_reg1.x][(_reg1.y + 1)]))) {
            _reg7 = {x: _reg1.x, y: (_reg1.y + 1)};
            _reg5 = (_reg5 + 1);
        } else {
            if (((maze[_reg1.x][_reg1.y][1] == 0) && (_reg1.y < (maze[_reg1.x].length - 1)))) {
                _reg4 = Math.max(1, Math.min((_reg2[_reg1.x][(_reg1.y + 1)] - 1), _reg4));
            }
        }
        if ((_reg5 == 1)) {
            _reg2[_reg1.x][_reg1.y] = _reg4;
            _reg8.push(_reg7);
        }
        if ((_reg5 == 0)) {
            _reg2[_reg1.x][_reg1.y] = _reg4;
        }
        goto L_00240;
    }
    return _reg2;
}
function calcDistances(maze, startx, starty) {
    _reg3 = new Array(maze.length);
    _reg6 = 0;
L_00041:
    if ((_reg6 < _reg3.length)) {
        _reg3[_reg6] = new Array(maze[_reg6].length);
        _reg6 = (_reg6 + 1);
        goto L_00041;
    }
    _reg4 = new Array();
    _reg5 = new Array();
    _reg5.push({x: startx, y: starty});
    _reg7 = 0;
    _reg3[startx][starty] = 0;
L_00215:
    if ((_reg7 < _reg5.length)) {
        _reg1 = _reg5[_reg7];
        _reg7 = (_reg7 + 1);
        _reg4[(_reg1.x + (_reg1.y * maze.length))] = true;
        if (((maze[_reg1.x][_reg1.y][2] == 0) && (_reg1.x > 0))) {
            if ((_reg4[((_reg1.x - 1) + (_reg1.y * maze.length))] == undefined)) {
                _reg4[((_reg1.x - 1) + (_reg1.y * maze.length))] = true;
                _reg3[(_reg1.x - 1)][_reg1.y] = (_reg3[_reg1.x][_reg1.y] + 1);
                _reg5.push({x: (_reg1.x - 1), y: _reg1.y});
            }
        }
        if (((maze[(_reg1.x + 1)][_reg1.y][2] == 0) && (_reg1.x < (maze.length - 1)))) {
            if ((_reg4[((_reg1.x + 1) + (_reg1.y * maze.length))] == undefined)) {
                _reg4[((_reg1.x + 1) + (_reg1.y * maze.length))] = true;
                _reg3[(_reg1.x + 1)][_reg1.y] = (_reg3[_reg1.x][_reg1.y] + 1);
                _reg5.push({x: (_reg1.x + 1), y: _reg1.y});
            }
        }
        if (((maze[_reg1.x][(_reg1.y - 1)][1] == 0) && (_reg1.y > 0))) {
            if ((_reg4[(_reg1.x + ((_reg1.y - 1) * maze.length))] == undefined)) {
                _reg4[(_reg1.x + ((_reg1.y - 1) * maze.length))] = true;
                _reg3[_reg1.x][(_reg1.y - 1)] = (_reg3[_reg1.x][_reg1.y] + 1);
                _reg5.push({x: _reg1.x, y: (_reg1.y - 1)});
            }
        }
        if (((maze[_reg1.x][_reg1.y][1] == 0) && (_reg1.y < (maze[_reg1.x].length - 1)))) {
            if ((_reg4[(_reg1.x + ((_reg1.y + 1) * maze.length))] == undefined)) {
                _reg4[(_reg1.x + ((_reg1.y + 1) * maze.length))] = true;
                _reg3[_reg1.x][(_reg1.y + 1)] = (_reg3[_reg1.x][_reg1.y] + 1);
                _reg5.push({x: _reg1.x, y: (_reg1.y + 1)});
            }
        }
        if (((((((maze[_reg1.x][_reg1.y][1] == 0) && (maze[_reg1.x][_reg1.y][2] == 0)) && (maze[(_reg1.x - 1)][_reg1.y][1] == 0)) && (maze[_reg1.x][(_reg1.y + 1)][2] == 0)) && (_reg1.x > 0)) && (_reg1.y < (maze[_reg1.x].length - 1)))) {
            if ((_reg4[((_reg1.x - 1) + ((_reg1.y + 1) * maze.length))] == undefined)) {
                _reg4[((_reg1.x - 1) + ((_reg1.y + 1) * maze.length))] = true;
                _reg3[(_reg1.x - 1)][(_reg1.y + 1)] = (_reg3[_reg1.x][_reg1.y] + 1.414214);
                _reg5.push({x: (_reg1.x - 1), y: (_reg1.y + 1)});
            }
        }
        if (((((((maze[_reg1.x][_reg1.y][1] == 0) && (maze[(_reg1.x + 1)][_reg1.y][2] == 0)) && (maze[(_reg1.x + 1)][_reg1.y][1] == 0)) && (maze[(_reg1.x + 1)][(_reg1.y + 1)][2] == 0)) && (_reg1.x < (maze.length - 1))) && (_reg1.y < (maze[_reg1.x].length - 1)))) {
            if ((_reg4[((_reg1.x + 1) + ((_reg1.y + 1) * maze.length))] == undefined)) {
                _reg4[((_reg1.x + 1) + ((_reg1.y + 1) * maze.length))] = true;
                _reg3[(_reg1.x + 1)][(_reg1.y + 1)] = (_reg3[_reg1.x][_reg1.y] + 1.414214);
                _reg5.push({x: (_reg1.x + 1), y: (_reg1.y + 1)});
            }
        }
        if (((((((maze[_reg1.x][_reg1.y][2] == 0) && (maze[_reg1.x][(_reg1.y - 1)][1] == 0)) && (maze[_reg1.x][(_reg1.y - 1)][2] == 0)) && (maze[(_reg1.x - 1)][(_reg1.y - 1)][1] == 0)) && (_reg1.x > 0)) && (_reg1.y > 0))) {
            if ((_reg4[((_reg1.x - 1) + ((_reg1.y - 1) * maze.length))] == undefined)) {
                _reg4[((_reg1.x - 1) + ((_reg1.y - 1) * maze.length))] = true;
                _reg3[(_reg1.x - 1)][(_reg1.y - 1)] = (_reg3[_reg1.x][_reg1.y] + 1.414214);
                _reg5.push({x: (_reg1.x - 1), y: (_reg1.y - 1)});
            }
        }
        if (((((((maze[(_reg1.x + 1)][_reg1.y][2] == 0) && (maze[_reg1.x][(_reg1.y - 1)][1] == 0)) && (maze[(_reg1.x + 1)][(_reg1.y - 1)][1] == 0)) && (maze[(_reg1.x + 1)][(_reg1.y - 1)][2] == 0)) && (_reg1.x < (maze.length - 1))) && (_reg1.y > 0))) {
            if ((_reg4[((_reg1.x + 1) + ((_reg1.y - 1) * maze.length))] == undefined)) {
                _reg4[((_reg1.x + 1) + ((_reg1.y - 1) * maze.length))] = true;
                _reg3[(_reg1.x + 1)][(_reg1.y - 1)] = (_reg3[_reg1.x][_reg1.y] + 1.414214);
                _reg5.push({x: (_reg1.x + 1), y: (_reg1.y - 1)});
            }
        }
        goto L_00215;
    }
    return _reg3;
}
function getShortestPath(maze, startx, starty, endx, endy) {
    _reg1 = calcDistances(maze, startx, starty);
    return getShortestPathWithDistances(maze, _reg1, startx, starty, endx, endy);
}
function getShortestPathWithDistances(maze, distances, startx, starty, endx, endy) {
    _reg10 = new Array();
    _reg1 = endx;
    _reg2 = endy;
    _reg11 = distances[_reg1][_reg2];
    _reg4 = _reg11;
    _reg6 = endx;
    _reg7 = endy;
L_00089:
    _reg10.push({x: _reg1, y: _reg2});
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[_reg1][_reg2][2] == 0)) && (maze[(_reg1 - 1)][_reg2][1] == 0)) && (maze[_reg1][(_reg2 + 1)][2] == 0)) && (_reg1 > 0)) && (_reg2 < (maze[_reg1].length - 1))) && (distances[(_reg1 - 1)][(_reg2 + 1)] < _reg4))) {
        _reg4 = distances[(_reg1 - 1)][(_reg2 + 1)];
        _reg6 = (_reg1 - 1);
        _reg7 = (_reg2 + 1);
    }
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[(_reg1 + 1)][_reg2][2] == 0)) && (maze[(_reg1 + 1)][_reg2][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 + 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 < (maze[_reg1].length - 1))) && (distances[(_reg1 + 1)][(_reg2 + 1)] < _reg4))) {
        _reg4 = distances[(_reg1 + 1)][(_reg2 + 1)];
        _reg6 = (_reg1 + 1);
        _reg7 = (_reg2 + 1);
    }
    if ((((((((maze[_reg1][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[_reg1][(_reg2 - 1)][2] == 0)) && (maze[(_reg1 - 1)][(_reg2 - 1)][1] == 0)) && (_reg1 > 0)) && (_reg2 > 0)) && (distances[(_reg1 - 1)][(_reg2 - 1)] < _reg4))) {
        _reg4 = distances[(_reg1 - 1)][(_reg2 - 1)];
        _reg6 = (_reg1 - 1);
        _reg7 = (_reg2 - 1);
    }
    if ((((((((maze[(_reg1 + 1)][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 > 0)) && (distances[(_reg1 + 1)][(_reg2 - 1)] < _reg4))) {
        _reg4 = distances[(_reg1 + 1)][(_reg2 - 1)];
        _reg6 = (_reg1 + 1);
        _reg7 = (_reg2 - 1);
    }
    if ((((maze[_reg1][_reg2][2] == 0) && (_reg1 > 0)) && (distances[(_reg1 - 1)][_reg2] < _reg4))) {
        _reg4 = distances[(_reg1 - 1)][_reg2];
        _reg6 = (_reg1 - 1);
        _reg7 = _reg2;
    }
    if ((((maze[(_reg1 + 1)][_reg2][2] == 0) && (_reg1 < (maze.length - 1))) && (distances[(_reg1 + 1)][_reg2] < _reg4))) {
        _reg4 = distances[(_reg1 + 1)][_reg2];
        _reg6 = (_reg1 + 1);
        _reg7 = _reg2;
    }
    if ((((maze[_reg1][(_reg2 - 1)][1] == 0) && (_reg2 > 0)) && (distances[_reg1][(_reg2 - 1)] < _reg4))) {
        _reg4 = distances[_reg1][(_reg2 - 1)];
        _reg6 = _reg1;
        _reg7 = (_reg2 - 1);
    }
    if ((((maze[_reg1][_reg2][1] == 0) && (_reg2 < (maze[_reg1].length - 1))) && (distances[_reg1][(_reg2 + 1)] < _reg4))) {
        _reg4 = distances[_reg1][(_reg2 + 1)];
        _reg6 = _reg1;
        _reg7 = (_reg2 + 1);
    }
    _reg11 = _reg4;
    _reg1 = _reg6;
    _reg2 = _reg7;
    if (((_reg1 != startx) || (_reg2 != starty))) goto L_00089;
    _reg10.reverse();
    return _reg10;
}
function optimizeShortestPath(maze, path) {
    _reg2 = path.pop();
    _reg3 = path.pop();
    _reg4 = path[(path.length - 1)];
    if (checkClearPath(maze, _reg4, _reg2)) {
        path.push(_reg2);
    } else {
        path.push(_reg3);
        path.push(_reg2);
    }
}
function checkClearPath(maze, start, end) {
    _reg10 = Math.sqrt((((start.x - end.x) * (start.x - end.x)) + ((start.y - end.y) * (start.y - end.y))));
    _reg5 = ((end.x - start.x) / _reg10);
    _reg6 = ((end.y - start.y) / _reg10);
    _reg8 = (start.x + 0.5);
    _reg7 = (start.y + 0.5);
    _reg1 = Math.floor(_reg8);
    _reg2 = Math.floor(_reg7);
L_00249:
    if (((_reg1 != end.x) || (_reg2 != end.y))) {
        if (((((_reg5 < 0) && (_reg6 > 0)) && (_reg1 > end.x)) && (_reg2 < end.y))) {
            if (!(((((((maze[_reg1][_reg2][1] == 0) && (maze[_reg1][_reg2][2] == 0)) && (maze[(_reg1 - 1)][_reg2][1] == 0)) && (maze[_reg1][(_reg2 + 1)][2] == 0)) && (_reg1 > 0)) && (_reg2 < (maze[_reg1].length - 1))))) {
                return false;
            }
        }
        if (((((_reg5 > 0) && (_reg6 > 0)) && (_reg1 < end.x)) && (_reg2 < end.y))) {
            if (!(((((((maze[_reg1][_reg2][1] == 0) && (maze[(_reg1 + 1)][_reg2][2] == 0)) && (maze[(_reg1 + 1)][_reg2][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 + 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 < (maze[_reg1].length - 1))))) {
                return false;
            }
        }
        if (((((_reg5 < 0) && (_reg6 < 0)) && (_reg1 > end.x)) && (_reg2 > end.y))) {
            if (!(((((((maze[_reg1][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[_reg1][(_reg2 - 1)][2] == 0)) && (maze[(_reg1 - 1)][(_reg2 - 1)][1] == 0)) && (_reg1 > 0)) && (_reg2 > 0)))) {
                return false;
            }
        }
        if (((((_reg5 > 0) && (_reg6 < 0)) && (_reg1 < end.x)) && (_reg2 > end.y))) {
            if (!(((((((maze[(_reg1 + 1)][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 > 0)))) {
                return false;
            }
        }
        if (((_reg5 < 0) && (_reg6 == 0))) {
            if (!(((maze[_reg1][_reg2][2] == 0) && (_reg1 > 0)))) {
                return false;
            }
        }
        if (((_reg5 > 0) && (_reg6 == 0))) {
            if (!(((maze[(_reg1 + 1)][_reg2][2] == 0) && (_reg1 < (maze.length - 1))))) {
                return false;
            }
        }
        if (((_reg5 == 0) && (_reg6 < 0))) {
            if (!(((maze[_reg1][(_reg2 - 1)][1] == 0) && (_reg2 > 0)))) {
                return false;
            }
        }
        if (((_reg5 == 0) && (_reg6 > 0))) {
            if (!(((maze[_reg1][_reg2][1] == 0) && (_reg2 < (maze[_reg1].length - 1))))) {
                return false;
            }
        }
        _reg8 = (_reg8 + _reg5);
        _reg7 = (_reg7 + _reg6);
        _reg1 = Math.floor(_reg8);
        _reg2 = Math.floor(_reg7);
        goto L_00249;
    }
    return true;
}
function followGradientPathWithDistances(maze, distances, startx, starty, maxLength) {
    _reg12 = new Array();
    _reg1 = startx;
    _reg2 = starty;
    _reg6 = startx;
    _reg7 = starty;
    _reg11 = distances[_reg1][_reg2];
    _reg4 = _reg11;
L_00089:
    var foundPlace = false;
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[_reg1][_reg2][2] == 0)) && (maze[(_reg1 - 1)][_reg2][1] == 0)) && (maze[_reg1][(_reg2 + 1)][2] == 0)) && (_reg1 > 0)) && (_reg2 < (maze[_reg1].length - 1))) && (distances[(_reg1 - 1)][(_reg2 + 1)] > _reg4))) {
        _reg4 = distances[(_reg1 - 1)][(_reg2 + 1)];
        _reg6 = (_reg1 - 1);
        _reg7 = (_reg2 + 1);
        foundPlace = true;
    }
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[(_reg1 + 1)][_reg2][2] == 0)) && (maze[(_reg1 + 1)][_reg2][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 + 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 < (maze[_reg1].length - 1))) && (distances[(_reg1 + 1)][(_reg2 + 1)] > _reg4))) {
        _reg4 = distances[(_reg1 + 1)][(_reg2 + 1)];
        _reg6 = (_reg1 + 1);
        _reg7 = (_reg2 + 1);
        foundPlace = true;
    }
    if ((((((((maze[_reg1][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[_reg1][(_reg2 - 1)][2] == 0)) && (maze[(_reg1 - 1)][(_reg2 - 1)][1] == 0)) && (_reg1 > 0)) && (_reg2 > 0)) && (distances[(_reg1 - 1)][(_reg2 - 1)] > _reg4))) {
        _reg4 = distances[(_reg1 - 1)][(_reg2 - 1)];
        _reg6 = (_reg1 - 1);
        _reg7 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((((((maze[(_reg1 + 1)][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 > 0)) && (distances[(_reg1 + 1)][(_reg2 - 1)] > _reg4))) {
        _reg4 = distances[(_reg1 + 1)][(_reg2 - 1)];
        _reg6 = (_reg1 + 1);
        _reg7 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((maze[_reg1][_reg2][2] == 0) && (_reg1 > 0)) && (distances[(_reg1 - 1)][_reg2] > _reg4))) {
        _reg4 = distances[(_reg1 - 1)][_reg2];
        _reg6 = (_reg1 - 1);
        _reg7 = _reg2;
        foundPlace = true;
    }
    if ((((maze[(_reg1 + 1)][_reg2][2] == 0) && (_reg1 < (maze.length - 1))) && (distances[(_reg1 + 1)][_reg2] > _reg4))) {
        _reg4 = distances[(_reg1 + 1)][_reg2];
        _reg6 = (_reg1 + 1);
        _reg7 = _reg2;
        foundPlace = true;
    }
    if ((((maze[_reg1][(_reg2 - 1)][1] == 0) && (_reg2 > 0)) && (distances[_reg1][(_reg2 - 1)] > _reg4))) {
        _reg4 = distances[_reg1][(_reg2 - 1)];
        _reg6 = _reg1;
        _reg7 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((maze[_reg1][_reg2][1] == 0) && (_reg2 < (maze[_reg1].length - 1))) && (distances[_reg1][(_reg2 + 1)] > _reg4))) {
        _reg4 = distances[_reg1][(_reg2 + 1)];
        _reg6 = _reg1;
        _reg7 = (_reg2 + 1);
        foundPlace = true;
    }
    _reg11 = _reg4;
    _reg1 = _reg6;
    _reg2 = _reg7;
    _reg12.push({x: _reg1, y: _reg2});
    maxLength = (maxLength - 1);
    if ((foundPlace && (maxLength > 0))) goto L_00089;
    return _reg12;
}
function followGradientPathWithDistancesAndDeadEnds(maze, distances, deadEnds, startx, starty, maxLength) {
    _reg16 = new Array();
    _reg1 = startx;
    _reg2 = starty;
    _reg7 = startx;
    _reg8 = starty;
    _reg9 = (distances[_reg1][_reg2] - deadEnds[_reg1][_reg2]);
    _reg4 = _reg9;
L_00104:
    var foundPlace = false;
    _reg12 = _reg9;
    _reg10 = 0;
    _reg11 = 0;
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[_reg1][_reg2][2] == 0)) && (maze[(_reg1 - 1)][_reg2][1] == 0)) && (maze[_reg1][(_reg2 + 1)][2] == 0)) && (_reg1 > 0)) && (_reg2 < (maze[_reg1].length - 1))) && ((distances[(_reg1 - 1)][(_reg2 + 1)] - deadEnds[(_reg1 - 1)][(_reg2 + 1)]) > _reg4))) {
        _reg4 = (distances[(_reg1 - 1)][(_reg2 + 1)] - deadEnds[(_reg1 - 1)][(_reg2 + 1)]);
        _reg7 = (_reg1 - 1);
        _reg8 = (_reg2 + 1);
        foundPlace = true;
    }
    if ((((((((maze[_reg1][_reg2][1] == 0) && (maze[(_reg1 + 1)][_reg2][2] == 0)) && (maze[(_reg1 + 1)][_reg2][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 + 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 < (maze[_reg1].length - 1))) && ((distances[(_reg1 + 1)][(_reg2 + 1)] - deadEnds[(_reg1 + 1)][(_reg2 + 1)]) > _reg4))) {
        _reg4 = (distances[(_reg1 + 1)][(_reg2 + 1)] - deadEnds[(_reg1 + 1)][(_reg2 + 1)]);
        _reg7 = (_reg1 + 1);
        _reg8 = (_reg2 + 1);
        foundPlace = true;
    }
    if ((((((((maze[_reg1][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[_reg1][(_reg2 - 1)][2] == 0)) && (maze[(_reg1 - 1)][(_reg2 - 1)][1] == 0)) && (_reg1 > 0)) && (_reg2 > 0)) && ((distances[(_reg1 - 1)][(_reg2 - 1)] - deadEnds[(_reg1 - 1)][(_reg2 - 1)]) > _reg4))) {
        _reg4 = (distances[(_reg1 - 1)][(_reg2 - 1)] - deadEnds[(_reg1 - 1)][(_reg2 - 1)]);
        _reg7 = (_reg1 - 1);
        _reg8 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((((((maze[(_reg1 + 1)][_reg2][2] == 0) && (maze[_reg1][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][1] == 0)) && (maze[(_reg1 + 1)][(_reg2 - 1)][2] == 0)) && (_reg1 < (maze.length - 1))) && (_reg2 > 0)) && ((distances[(_reg1 + 1)][(_reg2 - 1)] - deadEnds[(_reg1 + 1)][(_reg2 - 1)]) > _reg4))) {
        _reg4 = (distances[(_reg1 + 1)][(_reg2 - 1)] - deadEnds[(_reg1 + 1)][(_reg2 - 1)]);
        _reg7 = (_reg1 + 1);
        _reg8 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((maze[_reg1][_reg2][2] == 0) && (_reg1 > 0)) && ((distances[(_reg1 - 1)][_reg2] - deadEnds[(_reg1 - 1)][_reg2]) > _reg4))) {
        _reg4 = (distances[(_reg1 - 1)][_reg2] - deadEnds[(_reg1 - 1)][_reg2]);
        _reg7 = (_reg1 - 1);
        _reg8 = _reg2;
        foundPlace = true;
    }
    if ((((maze[(_reg1 + 1)][_reg2][2] == 0) && (_reg1 < (maze.length - 1))) && ((distances[(_reg1 + 1)][_reg2] - deadEnds[(_reg1 + 1)][_reg2]) > _reg4))) {
        _reg4 = (distances[(_reg1 + 1)][_reg2] - deadEnds[(_reg1 + 1)][_reg2]);
        _reg7 = (_reg1 + 1);
        _reg8 = _reg2;
        foundPlace = true;
    }
    if ((((maze[_reg1][(_reg2 - 1)][1] == 0) && (_reg2 > 0)) && ((distances[_reg1][(_reg2 - 1)] - deadEnds[_reg1][(_reg2 - 1)]) > _reg4))) {
        _reg4 = (distances[_reg1][(_reg2 - 1)] - deadEnds[_reg1][(_reg2 - 1)]);
        _reg7 = _reg1;
        _reg8 = (_reg2 - 1);
        foundPlace = true;
    }
    if ((((maze[_reg1][_reg2][1] == 0) && (_reg2 < (maze[_reg1].length - 1))) && ((distances[_reg1][(_reg2 + 1)] - deadEnds[_reg1][(_reg2 + 1)]) > _reg4))) {
        _reg4 = (distances[_reg1][(_reg2 + 1)] - deadEnds[_reg1][(_reg2 + 1)]);
        _reg7 = _reg1;
        _reg8 = (_reg2 + 1);
        foundPlace = true;
    }
    _reg9 = _reg4;
    _reg1 = _reg7;
    _reg2 = _reg8;
    _reg16.push({x: _reg1, y: _reg2});
    maxLength = (maxLength - 1);
    if ((foundPlace && (maxLength > 0))) goto L_00104;
    return _reg16;
}
function drawMaze(maze, scale) {
    _root.game.createEmptyMovieClip("mazebg", -1000);
    _root.game.createEmptyMovieClip("mazemc", _root.game.getNextHighestDepth());
    var mazeWidth = Math.floor((maze.length * scale));
    var mazeHeight = Math.floor((maze[0].length * scale));
    var lineThickness = Math.floor((scale / 16));
    var edgeThickness = 1;
    with (_root.game.mazebg) {
        lineStyle(undefined, 0, 100, true, "normal", "square", "square");
        var x = 0;
    L_00050:
        if ((x < maze.length)) {
            var y = 0;
        L_00090:
            if ((y < maze[x].length)) {
                if ((maze[x][y][0] != 0)) {
                    moveTo(((Math.floor((x * scale)) - lineThickness) - edgeThickness), ((Math.floor((y * scale)) - lineThickness) - edgeThickness));
                    beginFill(0, 100);
                    lineTo(((Math.floor(((x + 1) * scale)) + lineThickness) + edgeThickness), ((Math.floor((y * scale)) - lineThickness) - edgeThickness));
                    lineTo(((Math.floor(((x + 1) * scale)) + lineThickness) + edgeThickness), ((Math.floor(((y + 1) * scale)) + lineThickness) + edgeThickness));
                    lineTo(((Math.floor((x * scale)) - lineThickness) - edgeThickness), ((Math.floor(((y + 1) * scale)) + lineThickness) + edgeThickness));
                    endFill();
                }
                y = (y + 1);
                goto L_00090;
            }
            x = (x + 1);
            goto L_00050;
        }
        lineStyle(undefined, 0, 100, true, "normal", "square", "square");
        var x = 0;
    L_00733:
        if ((x < maze.length)) {
            var y = 0;
        L_00773:
            if ((y < maze[x].length)) {
                if ((maze[x][y][0] != 0)) {
                    moveTo(Math.floor((x * scale)), Math.floor((y * scale)));
                    beginFill(15132390, 100);
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor((y * scale)));
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor(((y + 1) * scale)));
                    lineTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                    endFill();
                }
                y = (y + 1);
                goto L_00773;
            }
            x = (x + 1);
            goto L_00733;
        }
    }
    with (_root.game.mazemc) {
        lineStyle((2 * lineThickness), 5066061, 100, true, "normal", "square", "square");
        var x = 0;
    L_00057:
        if ((x < maze.length)) {
            var y = 0;
        L_00097:
            if ((y < maze[x].length)) {
                moveTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                if ((maze[x][y][1] != 0)) {
                    lineTo(Math.floor(((x + 1) * scale)), Math.floor(((y + 1) * scale)));
                }
                moveTo(Math.floor((x * scale)), Math.floor((y * scale)));
                if ((maze[x][y][2] != 0)) {
                    lineTo(Math.floor((x * scale)), Math.floor(((y + 1) * scale)));
                }
                y = (y + 1);
                goto L_00097;
            }
            x = (x + 1);
            goto L_00057;
        }
        var x = 0;
    L_00596:
        if ((x < maze.length)) {
            if ((maze[x][0][0] != 0)) {
                moveTo(Math.floor((x * scale)), 0);
                lineTo(Math.floor(((x + 1) * scale)), 0);
            }
            if ((maze[x][(maze[x].length - 1)][0] != 0)) {
                moveTo(Math.floor((x * scale)), Math.floor((maze[x].length * scale)));
                lineTo(Math.floor(((x + 1) * scale)), Math.floor((maze[x].length * scale)));
            }
            x = (x + 1);
            goto L_00596;
        }
        var y = 0;
    L_01075:
        if ((y < maze[0].length)) {
            if ((maze[0][y][0] != 0)) {
                moveTo(0, Math.floor(((y + 1) * scale)));
                lineTo(0, Math.floor((y * scale)));
            }
            if ((maze[(maze.length - 1)][y][0] != 0)) {
                moveTo(Math.floor((maze.length * scale)), Math.floor(((y + 1) * scale)));
                lineTo(Math.floor((maze.length * scale)), Math.floor((y * scale)));
            }
            y = (y + 1);
            goto L_01075;
        }
    }
}
function drawReachable(points) {
    _root.clear();
    _root.lineStyle(3, 43520);
    _reg2 = 0;
L_00059:
    if ((_reg2 < points.length)) {
        _root.moveTo(((points[_reg2].x * 10) + 5), ((points[_reg2].y * 10) + 5));
        _root.lineTo(((points[_reg2].x * 10) + 5), ((points[_reg2].y * 10) + 6));
        _reg2 = (_reg2 + 1);
        goto L_00059;
    }
}
function drawTanks(tanks) {
    _reg2 = 0;
L_00017:
    if ((_reg2 < tanks.length)) {
        _root.lineStyle(5, (5570560 * _reg2));
        _root.moveTo(((tanks[_reg2].x * 10) + 5), ((tanks[_reg2].y * 10) + 5));
        _root.lineTo(((tanks[_reg2].x * 10) + 5), ((tanks[_reg2].y * 10) + 6));
        _reg2 = (_reg2 + 1);
        goto L_00017;
    }
}
function drawDeadEnds(deadEnds) {
    _reg3 = 0;
L_00017:
    if ((_reg3 < deadEnds.length)) {
        _reg2 = 0;
    L_00051:
        if ((_reg2 < deadEnds[_reg3].length)) {
            if (deadEnds[_reg3][_reg2]) {
                _reg4 = 0;
            L_00111:
                if ((_reg4 < deadEnds[_reg3][_reg2])) {
                    _root.game.mazebg.lineStyle(3, 16711680);
                    _root.game.mazebg.moveTo(((((_reg3 + 0.5) * _root.SCALE) - ((4 * deadEnds[_reg3][_reg2]) / 2)) + (4 * _reg4)), ((((_reg2 + 0.5) * _root.SCALE) - ((2 * deadEnds[_reg3][_reg2]) / 2)) + (2 * _reg4)));
                    _root.game.mazebg.lineTo((((((_reg3 + 0.5) * _root.SCALE) + 1) - ((4 * deadEnds[_reg3][_reg2]) / 2)) + (4 * _reg4)), ((((_reg2 + 0.5) * _root.SCALE) - ((2 * deadEnds[_reg3][_reg2]) / 2)) + (2 * _reg4)));
                    _reg4 = (_reg4 + 1);
                    goto L_00111;
                }
            } else {
                if ((deadEnds[_reg3][_reg2] != undefined)) {
                    _root.game.mazebg.lineStyle(5, 65280);
                    _root.game.mazebg.moveTo(((_reg3 + 0.5) * _root.SCALE), ((_reg2 + 0.5) * _root.SCALE));
                    _root.game.mazebg.lineTo((((_reg3 + 0.5) * _root.SCALE) + 1), ((_reg2 + 0.5) * _root.SCALE));
                }
            }
            _reg2 = (_reg2 + 1);
            goto L_00051;
        }
        _reg3 = (_reg3 + 1);
        goto L_00017;
    }
}
function drawPath(path) {
    _reg5 = ("path" + Math.random());
    _reg6 = (43520 + (Math.random() * 17408));
    _root.game.mazebg.createEmptyMovieClip(_reg5, _root.game.mazebg.getNextHighestDepth());
    _root.game.mazebg[_reg5].life = 25;
    _root.game.mazebg[_reg5].lineStyle(5, _reg6);
    _root.game.mazebg[_reg5].moveTo(((path[0].x + 0.5) * _root.SCALE), ((path[0].y + 0.5) * _root.SCALE));
    _reg3 = 1;
L_00328:
    if ((_reg3 < path.length)) {
        _root.game.mazebg[_reg5].lineTo(((path[_reg3].x + 0.5) * _root.SCALE), ((path[_reg3].y + 0.5) * _root.SCALE));
        _root.game.mazebg[_reg5].lineStyle(15, _reg6);
        _root.game.mazebg[_reg5].lineTo((((path[_reg3].x + 0.5) * _root.SCALE) + 1), ((path[_reg3].y + 0.5) * _root.SCALE));
        _root.game.mazebg[_reg5].lineStyle(5, _reg6);
        _reg3 = (_reg3 + 1);
        goto L_00328;
    }
    _root.game.mazebg[_reg5].onEnterFrame = function() {
        this.life = (this.life - 1);
        if ((this.life < 0)) {
            this.removeMovieClip();
        }
    };
}
function drawDir(x, y, xdir, ydir) {
    _reg3 = ("dir" + Math.random());
    _root.game.mazebg.createEmptyMovieClip(_reg3, _root.game.mazebg.getNextHighestDepth());
    _root.game.mazebg[_reg3].life = 25;
    _root.game.mazebg[_reg3].lineStyle(5, 16711680);
    _root.game.mazebg[_reg3].moveTo(x, y);
    _root.game.mazebg[_reg3].lineTo((x + 1), y);
    _root.game.mazebg[_reg3].lineStyle(3, 16711680);
    _root.game.mazebg[_reg3].lineTo((x + (xdir * 3)), (y + (ydir * 3)));
    _root.game.mazebg[_reg3].onEnterFrame = function() {
        this.life = (this.life - 1);
        if ((this.life < 0)) {
            this.removeMovieClip();
        }
    };
}
function deployTank(position, number, scale) {
    _root.game.attachMovie("gameTank", ("tank" + number), _root.game.getNextHighestDepth());
    _root.game[("tank" + number)]._x = (((position.x + 0.5) * scale) + _root.game.mazemc._x);
    _root.game[("tank" + number)]._y = (((position.y + 0.5) * scale) + _root.game.mazemc._y);
    _root.game[("tank" + number)]._rotation = (Math.floor((Math.random() * 36)) * 10);
    _root.game[("tank" + number)]._xscale = (0.55 * scale);
    _root.game[("tank" + number)]._yscale = (0.55 * scale);
    _root.game[("tank" + number)].base.gotoAndStop(1);
    _root.game[("tank" + number)].turret.gotoAndStop(1);
    _reg7 = number;
    _root.game[("tank" + number)].baseColor = parseInt(_root.loginInfo[(("p" + (number + 1)) + "trac")]);
    _root.game[("tank" + number)].turretColor = parseInt(_root.loginInfo[(("p" + (number + 1)) + "turc")]);
    _root.game[("tank" + number)].username = _root.loginInfo[(("p" + (number + 1)) + "n")];
    _root.game[("tank" + number)].playerNumber = number;
    _reg7 = _root.loginInfo.playerNumToControlNum[number];
    if (_root.loginInfo.actualRankedPlayers[number]) {
        _reg4 = _root.game.createEmptyMovieClip(("nameTag" + number), _root.game.getNextHighestDepth());
        _reg4.trackTank = _root.game[("tank" + number)];
        _reg4.lifetime = 50;
        _reg4.name = _reg4.createTextField("name", _reg4.getNextHighestDepth(), 0, -20, 1, 1);
        _reg4.name.autoSize = "left";
        _reg4.name.text = _root.loginInfo[(("p" + (number + 1)) + "n")];
        _reg5 = new TextFormat();
        _reg5.bold = true;
        _reg5.font = "eurostile";
        _reg5.size = 18;
        _reg5.color = parseInt(_root.loginInfo[(("p" + (number + 1)) + "trac")]);
        _reg4.name.embedFonts = true;
        _reg4.name.setTextFormat(_reg5);
        _reg4._x = (_reg4.trackTank._x - (_reg4.name._width / 2));
        _reg4._y = Math.max(10, (_reg4.trackTank._y - (0.55 * scale)));
        _reg6 = _reg4.name.filters;
        _reg6.push(new flash.filters.DropShadowFilter(3, 90, 0, 0.5, 5, 5));
        _reg4.name.filters = _reg6;
        _reg4.onEnterFrame = function() {
            this._x = (this.trackTank._x - (this.name._width / 2));
            this._y = Math.max(10, (this.trackTank._y - (0.55 * scale)));
            this.lifetime = (this.lifetime - 1);
            if ((this.lifetime <= 0)) {
                this._alpha = (this._alpha - 10);
                if ((this._alpha <= 0)) {
                    this.removeMovieClip();
                }
            }
            if (!(this.trackTank.alive)) {
                this.lifetime = 0;
            }
        };
    }
    _reg0 = _reg7;
    if ((_reg0 !== 0)) {
        if ((_reg0 === 1)) goto L_01730;
        if ((_reg0 === 2)) goto L_01900;
    } else {
        _root.game[("tank" + number)].KEYTURNLEFT = 83;
        _root.game[("tank" + number)].KEYFORWARD = 69;
        _root.game[("tank" + number)].KEYTURNRIGHT = 70;
        _root.game[("tank" + number)].KEYBACKUP = 68;
        _root.game[("tank" + number)].KEYFIRE = 81;
        _root.game[("tank" + number)].mouseTank = false;
        goto L_02439;
        _root.game[("tank" + number)].KEYTURNLEFT = 37;
        _root.game[("tank" + number)].KEYFORWARD = 38;
        _root.game[("tank" + number)].KEYTURNRIGHT = 39;
        _root.game[("tank" + number)].KEYBACKUP = 40;
        _root.game[("tank" + number)].KEYFIRE = 77;
        _root.game[("tank" + number)].mouseTank = false;
        goto L_02439;
        _root.game[("tank" + number)].mouseTank = true;
        Mouse.hide();
        _root.attachMovie("scopeCross", "scopeCross", _root.getNextHighestDepth());
        _root.attachMovie("scopeCircle", "scopeCircle", _root.getNextHighestDepth());
        deltaX = (_root.game.mazemc._xmouse - _root.game[("tank" + number)]._x);
        deltaY = (_root.game.mazemc._ymouse - _root.game[("tank" + number)]._y);
        deltaLength = Math.sqrt((Math.pow(deltaX, 2) + Math.pow(deltaY, 2)));
        _root.scopeCross._x = _root._xmouse;
        _root.scopeCross._y = _root._ymouse;
        if ((deltaLength > 60)) {
            _root.scopeCircle._x = ((_root.game._x + _root.game[("tank" + number)]._x) + ((deltaX / deltaLength) * 60));
            _root.scopeCircle._y = ((_root.game._y + _root.game[("tank" + number)]._y) + ((deltaY / deltaLength) * 60));
        } else {
            _root.scopeCircle._x = _root._xmouse;
            _root.scopeCircle._y = _root._ymouse;
        }
    }
    _root.game[("tank" + number)].scoreboard = _root[(("player" + (number + 1)) + "ScoreBoard")];
    _reg8 = new Color(_root.game[("tank" + number)].base.background);
    _reg8.setRGB(_root.game[("tank" + number)].baseColor);
    _root.setEquipment(_root.game[("tank" + number)], "none");
    _root.setWeapon(_root.game[("tank" + number)], STARTWEAPON);
    if (_root.mode2) {
        if ((_root.AIEnabled && (number == 2))) {
            AIDepth = _root.game[("tank" + number)].getNextHighestDepth();
            _root.game[("tank" + number)].attachMovie("tankTroubleAI", "AI", AIDepth);
            _root.game[("tank" + number)].AI.myTank = _root.game[("tank" + number)];
            _root.game[("tank" + number)].AI.myMaze = maze;
        }
    } else {
        if ((_root.AIEnabled && (number == 1))) {
            AIDepth = _root.game[("tank" + number)].getNextHighestDepth();
            _root.game[("tank" + number)].attachMovie("tankTroubleAI", "AI", AIDepth);
            _root.game[("tank" + number)].AI.myTank = _root.game[("tank" + number)];
            _root.game[("tank" + number)].AI.myMaze = maze;
        }
    }
}
function destroyTank(number) {
    if (_root.soundOn) {
        _root.soundExplosion.start();
        _root.soundExplosion2.start();
    }
    _root.game[("tank" + number)].alive = false;
    _root.game[("tank" + number)]._visible = false;
    _root.aliveCount = (_root.aliveCount - 1);
    _root.endCount = _root.NUMBEROFFRAMESBEFOREEND;
    _root.shake = Math.min(_root.MAXSHAKE, (_root.shake + 7));
    _reg5 = 0;
L_00203:
    if ((_reg5 < _root.NUMBEROFSMOKECLOUDS)) {
        _root.game.createEmptyMovieClip(((("smoke" + number) + "-") + _reg5), _root.game.getNextHighestDepth());
        s = _root.game[((("smoke" + number) + "-") + _reg5)];
        s.lineStyle((15 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_root.game[("tank" + number)]._x + (s.xspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s.y = ((_root.game[("tank" + number)]._y + (s.yspeed * (random(6) + 1))) + ((random(2) - 1) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (3 - (Math.random() * 2)));
            this.xspeed = (this.xspeed * 0.93);
            this.yspeed = (this.yspeed * 0.93);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg5 = (_reg5 + 1);
        goto L_00203;
    }
    _reg5 = 0;
L_01187:
    if ((_reg5 < _root.NUMBEROFFRAGMENTS)) {
        _root.game.mazebg.createEmptyMovieClip(((("fragment" + number) + "-") + _reg5), _root.game.mazebg.getNextHighestDepth());
        f = _root.game.mazebg[((("fragment" + number) + "-") + _reg5)];
        dir = ((Math.random() * 3.141593) * 2);
        speed = ((Math.random() * 3) + 1);
        f.xspeed = ((Math.cos(dir) * (speed / 1.5)) * (_root.SCALE / 50));
        f.yspeed = ((Math.sin(dir) * (speed / 1.5)) * (_root.SCALE / 50));
        f.rotspeed = ((Math.random() * 120) - 60);
        f.active = true;
        f.smokenamebase = ((("smoke-fragment" + number) + "-") + _reg5);
        f.smokecounter = 0;
        f.hitPoints = new Array();
        f.lineStyle(1, 0, 100, false, "none");
        if ((Math.random() > 0.4)) {
            f.beginFill(parseInt(_root.loginInfo[(("p" + (number + 1)) + "trac")]), 100);
        } else {
            f.beginFill(parseInt(_root.loginInfo[(("p" + (number + 1)) + "turc")]), 100);
        }
        point1 = {x: (random(10) - 5), y: (random(10) - 5)};
        point2 = {x: (random(10) - 5), y: (random(10) - 5)};
        point3 = {x: (random(10) - 5), y: (random(10) - 5)};
        point4 = {x: (random(10) - 5), y: (random(10) - 5)};
        center = {x: ((((point1.x + point2.x) + point3.x) + point4.x) / 4), y: ((((point1.y + point2.y) + point3.y) + point4.y) / 4)};
        f.moveTo(((point1.x - center.x) * (_root.SCALE / 50)), ((point1.y - center.y) * (_root.SCALE / 50)));
        f.lineTo(((point2.x - center.x) * (_root.SCALE / 50)), ((point2.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point2.x - center.x) * (_root.SCALE / 50)), y: ((point2.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point3.x - center.x) * (_root.SCALE / 50)), ((point3.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point3.x - center.x) * (_root.SCALE / 50)), y: ((point3.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point4.x - center.x) * (_root.SCALE / 50)), ((point4.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point4.x - center.x) * (_root.SCALE / 50)), y: ((point4.y - center.y) * (_root.SCALE / 50))});
        f.lineTo(((point1.x - center.x) * (_root.SCALE / 50)), ((point1.y - center.y) * (_root.SCALE / 50)));
        f.hitPoints.push({x: ((point1.x - center.x) * (_root.SCALE / 50)), y: ((point1.y - center.y) * (_root.SCALE / 50))});
        f.endFill();
        f.spawnCounter = 0;
        f.x = (_root.game[("tank" + number)]._x + (f.xspeed * (random(5) + 2)));
        f.y = (_root.game[("tank" + number)]._y + (f.yspeed * (random(5) + 2)));
        f._x = f.x;
        f._y = f.y;
        f._rotation = random(360);
        f.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            if (this.active) {
                this.spawnCounter = (this.spawnCounter + 1);
                if ((this.spawnCounter % 3)) {
                    _root.game.createEmptyMovieClip(((this.smokenamebase + "-") + this.smokecounter), _root.game.getNextHighestDepth());
                    s = _root.game[((this.smokenamebase + "-") + this.smokecounter)];
                    this.smokecounter = (this.smokecounter + 1);
                    s.lineStyle((3 * (_root.SCALE / 50)), (Math.round(random(4)) * 1118481), 30);
                    s.moveTo(0, 0);
                    s.lineTo(0, 1);
                    s.xspeed = ((Math.random() - 0.5) * (_root.SCALE / 50));
                    s.yspeed = ((Math.random() - 0.5) * (_root.SCALE / 50));
                    s.x = this._x;
                    s.y = this._y;
                    s._x = s.x;
                    s._y = s.y;
                    s.onEnterFrame = function() {
                        if (_root.frozen) {
                            return;
                        }
                        this._xscale = (this._xscale + 2);
                        this._yscale = (this._yscale + 2);
                        this._alpha = (this._alpha - (3 - (Math.random() * 3)));
                        this.xspeed = (this.xspeed * 0.9);
                        this.yspeed = (this.yspeed * 0.9);
                        this.x = (this.x + this.xspeed);
                        this.y = (this.y + this.yspeed);
                        this._x = this.x;
                        this._y = this.y;
                        if ((this._alpha <= 0)) {
                            this.removeMovieClip();
                        }
                    };
                }
                this.x = (this.x + this.xspeed);
                this.y = (this.y + this.yspeed);
                this._x = this.x;
                this._y = this.y;
                this.xspeed = (this.xspeed * 0.97);
                this.yspeed = (this.yspeed * 0.97);
                this.rotspeed = (this.rotspeed * 0.97);
                this._rotation = (this._rotation + this.rotspeed);
                if (this.hitCheck(this.hitPoints)) {
                    this.active = false;
                }
            }
            if ((!(this.active) || ((Math.abs(this.xspeed) < 0.5) && (Math.abs(this.yspeed) < 0.5)))) {
                this._alpha = (this._alpha - 5);
            }
            if ((this._alpha <= 0)) {
                this.active = false;
                this.removeMovieClip();
            }
        };
        f.hitCheck = function(points) {
            _reg3 = 0;
        L_00017:
            if ((_reg3 < points.length)) {
                point = {x: points[_reg3].x, y: points[_reg3].y};
                this.localToGlobal(point);
                if (_root.game.mazemc.hitTest(point.x, point.y, true)) {
                    return true;
                }
                _reg3 = (_reg3 + 1);
                goto L_00017;
            }
            return false;
        };
        _reg5 = (_reg5 + 1);
        goto L_01187;
    }
}
function lockedControl(owner, weapon) {
    _reg0 = weapon;
    if ((_reg0 !== "laser")) {
        if ((_reg0 === "deathRay")) goto L_00079;
        if ((_reg0 === "remote")) goto L_00094;
        if ((_reg0 === "elToro")) goto L_00103;
    } else {
        return !(owner.laserReady);
        goto L_00124;
        return !(owner.deathRayReady);
        goto L_00124;
        return owner.remoteControlling;
        return !(owner.elToroReady);
    }
    return false;
}
function weaponReady(owner, weapon) {
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00165;
        if ((_reg0 === "frag")) goto L_00179;
        if ((_reg0 === "gatling")) goto L_00190;
        if ((_reg0 === "homing")) goto L_00204;
        if ((_reg0 === "mine")) goto L_00218;
        if ((_reg0 === "remote")) goto L_00229;
        if ((_reg0 === "electric")) goto L_00244;
        if ((_reg0 === "deathRay")) goto L_00258;
        if ((_reg0 === "elToro")) goto L_00272;
    } else {
        return (owner.bulletsFired < _root.settingsMaxBullets);
        goto L_00286;
        return owner.laserReady;
        goto L_00286;
        return true;
        goto L_00286;
        return owner.gatlingReady;
        goto L_00286;
        return owner.homingReady;
        goto L_00286;
        return true;
        goto L_00286;
        return !(owner.remoteControlling);
        goto L_00286;
        return owner.electricReady;
        goto L_00286;
        return owner.deathRayReady;
        goto L_00286;
        return owner.elToroReady;
    }
}
function setWeapon(owner, weapon) {
    owner.currentWeapon = weapon;
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00752;
        if ((_reg0 === "frag")) goto L_01572;
        if ((_reg0 === "gatling")) goto L_02172;
        if ((_reg0 === "homing")) goto L_02772;
        if ((_reg0 === "mine")) goto L_03372;
        if ((_reg0 === "deathRay")) goto L_03989;
        if ((_reg0 === "elToro")) goto L_04589;
        if ((_reg0 === "remote")) goto L_05276;
        if ((_reg0 === "electric")) goto L_05876;
    } else {
        owner.turret.gotoAndStop(1);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        goto L_05881;
        owner.turret.gotoAndStop(5);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 2.7), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 2.7), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.base._width) / 4), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[5] = {x: (owner.base._width / 4), y: (((0 - owner.base._height) / 2) * 1.2)};
        owner.hitPointsFront[6] = {x: 0, y: (((0 - owner.turret._height) / 16) * 11.5)};
        owner.hitPointsFront[7] = {x: 0, y: (((0 - owner.turret._height) / 16) * 9)};
        _root.setEquipment(owner, "aimer");
        goto L_05881;
        owner.turret.gotoAndStop(7);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        goto L_05881;
        owner.turret.gotoAndStop(13);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 17) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 17) * 11)};
        goto L_05881;
        owner.turret.gotoAndStop(17);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        goto L_05881;
        owner.turret.gotoAndStop(35);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.minesLayed = 0;
        goto L_05881;
        owner.turret.gotoAndStop(20);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 17) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 17) * 11)};
        goto L_05881;
        owner.turret.gotoAndStop(33);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: 0, y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[5] = {x: ((0 - owner.turret._width) / 2), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[6] = {x: (owner.turret._width / 2), y: (((0 - owner.turret._height) / 16) * 11)};
        _root.setEquipment(owner, "elToro");
        goto L_05881;
        owner.turret.gotoAndStop(37);
        owner.hitPointsFront = new Array();
        owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
        owner.hitPointsFront[4] = {x: ((0 - owner.turret._width) / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        owner.hitPointsFront[5] = {x: (owner.turret._width / 6), y: (((0 - owner.turret._height) / 16) * 11)};
        goto L_05881;
    }
    _reg3 = new Color(owner.turret.background);
    _reg3.setRGB(owner.turretColor);
}
function setEquipment(owner, equ) {
    owner.equipment.removeMovieClip();
    owner.currentEquipment = equ;
    _reg0 = equ;
    if ((_reg0 !== "none")) {
        if ((_reg0 === "aimer")) goto L_00103;
        if ((_reg0 === "shield")) goto L_00128;
        if ((_reg0 === "elToro")) goto L_00153;
    } else {
        goto L_00178;
        owner.equipment = _root.addAimer(owner);
        goto L_00178;
        owner.equipment = _root.addShield(owner);
        goto L_00178;
        owner.equipment = _root.addElToro(owner);
    }
}
function fireWeapon(owner, weapon) {
    _reg0 = weapon;
    if ((_reg0 !== "bullet")) {
        if ((_reg0 === "laser")) goto L_00161;
        if ((_reg0 === "frag")) goto L_00180;
        if ((_reg0 === "gatling")) goto L_00199;
        if ((_reg0 === "deathRay")) goto L_00218;
        if ((_reg0 === "homing")) goto L_00237;
        if ((_reg0 === "mine")) goto L_00256;
        if ((_reg0 === "remote")) goto L_00275;
        if ((_reg0 === "elToro")) goto L_00294;
        if ((_reg0 === "electric")) goto L_00313;
    } else {
        fireBullet(owner);
        goto L_00332;
        fireLaser(owner);
        goto L_00332;
        fireFrag(owner);
        goto L_00332;
        fireGatling(owner);
        goto L_00332;
        fireDeathRay(owner);
        goto L_00332;
        fireHoming(owner);
        goto L_00332;
        layMine(owner);
        goto L_00332;
        fireRemote(owner);
        goto L_00332;
        chargeElToro(owner);
        goto L_00332;
        fireElectric(owner);
    }
}
function fireBullet(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundBullet.start();
    }
    bulletDepth = _root.game.getNextHighestDepth();
    bulletName = ("bullet" + bulletDepth);
    bullet = _root.game.attachMovie("bullet", bulletName, bulletDepth);
    owner.swapDepths(bullet);
    bullet.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet._x = bullet.x;
    bullet._y = bullet.y;
    bullet._xscale = (100 * (_root.SCALE / 50));
    bullet._yscale = (100 * (_root.SCALE / 50));
    bullet.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.lifetime = BULLETLIFETIME;
    bullet.deadly = BULLETDEADLY;
    bullet.owner = owner;
    owner.bulletsFired = (owner.bulletsFired + 1);
}
function fireLaser(owner) {
    if (_root.soundOn) {
        _root.soundLaser.start();
    }
    laserDepth = _root.game.getNextHighestDepth();
    laserName = ("laser" + laserDepth);
    laser = _root.game.attachMovie("laser", laserName, laserDepth);
    owner.swapDepths(laser);
    laser._x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    laser._y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    laser.x = 0;
    laser.y = 0;
    laser.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * LASERSPEED) / LASERHITCHECKINTERVALS) * (_root.SCALE / 50));
    laser.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * LASERSPEED) / LASERHITCHECKINTERVALS) * (_root.SCALE / 50));
    laser.lifetime = LASERLIFETIME;
    laser.deadly = LASERDEADLY;
    laser.active = true;
    laser.owner = owner;
    laser.laserColor = owner.turretColor;
    laser.moveTo(0, 0);
    owner.laserReady = false;
    setEquipment(owner, "none");
}
function fireFrag(owner) {
    if ((owner.fragFired && owner.alive)) {
        owner.lastFrag.detonate();
    } else {
        owner.turret.play();
        if (_root.soundOn) {
            _root.soundFragment.start();
        }
        fragDepth = _root.game.getNextHighestDepth();
        fragName = ("frag" + fragDepth);
        frag = _root.game.attachMovie("fragbomb", fragName, fragDepth);
        owner.swapDepths(frag);
        frag.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
        frag.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
        frag._x = frag.x;
        frag._y = frag.y;
        frag._xscale = (100 * (_root.SCALE / 50));
        frag._yscale = (100 * (_root.SCALE / 50));
        frag.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * FRAGSPEED) / FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
        frag.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * FRAGSPEED) / FRAGHITCHECKINTERVALS) * (_root.SCALE / 50));
        frag.lifetime = FRAGLIFETIME;
        frag.deadly = FRAGDEADLY;
        frag.level = _root.FRAGLEVELS;
        frag.owner = owner;
        owner.lastFrag = frag;
        owner.fragFired = true;
    }
}
function fireGatling(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundGatlingMotorStart.start();
    }
    gatlingDepth = _root.game.getNextHighestDepth();
    gatlingName = ("gatling" + gatlingDepth);
    gatling = _root.game.attachMovie("gatling", gatlingName, gatlingDepth);
    gatling.active = true;
    gatling.spinSpeed = 0;
    gatling.fireCounter = 0;
    gatling.bulletsLeft = GATLINGBULLETS;
    gatling.owner = owner;
    owner.gatlingReady = false;
}
function fireDeathRay(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundDeathRayCharge.start(1);
    }
    deathRayDepth = _root.game.mazebg.getNextHighestDepth();
    deathRayName = ("deathRay" + deathRayDepth);
    deathRay = _root.game.mazebg.attachMovie("deathRay", deathRayName, deathRayDepth);
    deathRay._x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    deathRay._y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    deathRay.xSpeed = (Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * (_root.SCALE / 16));
    deathRay.ySpeed = (Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * (_root.SCALE / 16));
    deathRay.active = false;
    deathRay.warmup = DEATHRAYWARMUPTIME;
    deathRay.lifetime = DEATHRAYLIFETIME;
    deathRay.owner = owner;
    owner.deathRayReady = false;
}
function fireHoming(owner) {
    if (_root.soundOn) {
        _root.soundHoming3.start();
    }
    homingDepth = _root.game.getNextHighestDepth();
    homingName = ("homing" + homingDepth);
    homing = _root.game.attachMovie("homingbullet", homingName, homingDepth);
    owner.swapDepths(homing);
    homing.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    homing.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    homing._x = homing.x;
    homing._y = homing.y;
    homing._rotation = owner._rotation;
    homing._xscale = (100 * (_root.SCALE / 50));
    homing._yscale = (100 * (_root.SCALE / 50));
    homing.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * HOMINGSPEED) / HOMINGHITCHECKINTERVALS) * (_root.SCALE / 50));
    homing.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * HOMINGSPEED) / HOMINGHITCHECKINTERVALS) * (_root.SCALE / 50));
    _reg6 = new Color(homing.background);
    _reg6.setRGB(owner.turretColor);
    homing.lifetime = HOMINGLIFETIME;
    homing.deadly = HOMINGDEADLY;
    homing.homing = false;
    homing.startuptime = HOMINGSTARTUPTIME;
    homing.soundCounter = 0;
    homing.owner = owner;
    homing.target = undefined;
    owner.homingReady = false;
    owner.turret.gotoAndStop(18);
    owner.hitPointsFront = new Array();
    owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[4] = {x: 0, y: ((0 - owner.base._height) / 2)};
    _reg7 = new Color(owner.turret.background);
    _reg7.setRGB(owner.turretColor);
    _reg4 = 0;
L_01371:
    if ((_reg4 < (3 * _root.HOMINGSMOKECLOUDS))) {
        _reg5 = _root.game.getNextHighestDepth();
        _root.game.createEmptyMovieClip(("homingSmoke-" + _reg5), _root.game.getNextHighestDepth());
        s = _root.game[("homingSmoke-" + _reg5)];
        s.lineStyle((8 * (_root.SCALE / 50)), (Math.round((random(4) + 6)) * 1118481), 40);
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = ((((2 * Math.random()) - 1) * (_root.SCALE / 50)) - (((Math.random() * Math.cos((((owner._rotation - 90) * 3.141593) / 180))) * SCALE) * 0.1));
        s.yspeed = ((((2 * Math.random()) - 1) * (_root.SCALE / 50)) - (((Math.random() * Math.sin((((owner._rotation - 90) * 3.141593) / 180))) * SCALE) * 0.1));
        s.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 2) / 16));
        s.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 2) / 16));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (4 - (Math.random() * 3)));
            this.xspeed = (this.xspeed * 0.9);
            this.yspeed = (this.yspeed * 0.9);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg4 = (_reg4 + 1);
        goto L_01371;
    }
}
function layMine(owner) {
    if (_root.soundOn) {
        _root.soundBullet.start();
    }
    mineDepth = _root.game.mazebg.getNextHighestDepth();
    mineName = ("mine-" + mineDepth);
    mine = _root.game.mazebg.attachMovie("mine", mineName, mineDepth);
    mine.x = owner._x;
    mine.y = owner._y;
    mine._rotation = (180 + owner._rotation);
    mine._x = mine.x;
    mine._y = mine.y;
    mine._xscale = (25 * (_root.SCALE / 50));
    mine._yscale = (25 * (_root.SCALE / 50));
    mine.xSpeed = ((((0 - Math.cos((((owner._rotation - 90) * 3.141593) / 180))) * MINESPEED) / MINEHITCHECKINTERVALS) * (_root.SCALE / 50));
    mine.ySpeed = ((((0 - Math.sin((((owner._rotation - 90) * 3.141593) / 180))) * MINESPEED) / MINEHITCHECKINTERVALS) * (_root.SCALE / 50));
    _reg3 = new Color(mine.background);
    _reg3.setRGB(owner.turretColor);
    mine.deadly = MINEDEADLY;
    mine.hideCounter = MINEHIDETIME;
    mine.landed = false;
    mine.armed = false;
    mine.detonating = false;
    mine.detonateCounter = MINEDETONATETIME;
    mine.owner = owner;
    owner.minesLayed = (owner.minesLayed + 1);
    if ((owner.minesLayed >= MINENUMBER)) {
        _root.setWeapon(owner, "bullet");
    }
}
function fireRemote(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundHoming3.start();
    }
    remoteDepth = _root.game.getNextHighestDepth();
    remoteName = ("remote" + remoteDepth);
    remote = _root.game.attachMovie("rCMissile", remoteName, remoteDepth);
    owner.swapDepths(remote);
    remote.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    remote.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    remote._x = remote.x;
    remote._y = remote.y;
    remote._rotation = owner._rotation;
    remote.turnSpeed = REMOTETURNSPEED;
    remote._xscale = (100 * (_root.SCALE / 50));
    remote._yscale = (100 * (_root.SCALE / 50));
    remote.xSpeed = (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * REMOTESPEED) / REMOTEHITCHECKINTERVALS) * (_root.SCALE / 50));
    remote.ySpeed = (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * REMOTESPEED) / REMOTEHITCHECKINTERVALS) * (_root.SCALE / 50));
    _reg6 = new Color(remote.background);
    _reg6.setRGB(owner.turretColor);
    remote.lifetime = REMOTELIFETIME;
    remote.deadly = REMOTEDEADLY;
    remote.owner = owner;
    owner.remoteControlling = true;
    tankSignalDepth = _root.game.getNextHighestDepth();
    tankSignalName = ("tankSignal" + tankSignalDepth);
    tankSignal = _root.game.attachMovie("rCSignal", tankSignalName, tankSignalDepth);
    tankSignal.sourceMC = owner;
    tankSignal.targetMC = remote;
    tankSignal.outgoing = true;
    tankSignal.initialDelay = 0;
    tankSignal.signalColor = owner.turretColor;
    tankSignal.signalOffsetX = -10;
    tankSignal.owner = owner;
    owner.turret.gotoAndStop(38);
    owner.hitPointsFront = new Array();
    owner.hitPointsFront[0] = {x: ((0 - owner.base._width) / 2), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[1] = {x: ((0 - owner.base._width) / 4), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[2] = {x: (owner.base._width / 4), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[3] = {x: (owner.base._width / 2), y: ((0 - owner.base._height) / 2)};
    owner.hitPointsFront[4] = {x: 0, y: ((0 - owner.base._height) / 2)};
    _reg7 = new Color(owner.turret.background);
    _reg7.setRGB(owner.turretColor);
    _reg4 = 0;
L_01558:
    if ((_reg4 < (3 * _root.HOMINGSMOKECLOUDS))) {
        _reg5 = _root.game.getNextHighestDepth();
        _root.game.createEmptyMovieClip(("remoteSmoke-" + _reg5), _root.game.getNextHighestDepth());
        s = _root.game[("remoteSmoke-" + _reg5)];
        s.lineStyle((8 * (_root.SCALE / 50)), (Math.round((random(4) + 6)) * 1118481), 40);
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = ((((2 * Math.random()) - 1) * (_root.SCALE / 50)) - (((Math.random() * Math.cos((((owner._rotation - 90) * 3.141593) / 180))) * SCALE) * 0.1));
        s.yspeed = ((((2 * Math.random()) - 1) * (_root.SCALE / 50)) - (((Math.random() * Math.sin((((owner._rotation - 90) * 3.141593) / 180))) * SCALE) * 0.1));
        s.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 2) / 16));
        s.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 2) / 16));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (4 - (Math.random() * 3)));
            this.xspeed = (this.xspeed * 0.9);
            this.yspeed = (this.yspeed * 0.9);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg4 = (_reg4 + 1);
        goto L_01558;
    }
}
function chargeElToro(owner) {
    owner.equipment.charging = true;
    owner.equipment.running = false;
    owner.equipment.chargeCounter = ELTOROCHARGETIME;
    owner.equipment.runCounter = ELTORORUNTIME;
    owner.elToroReady = false;
}
function fireElectric(owner) {
    owner.turret.play();
    if (_root.soundOn) {
        _root.soundBullet.start();
    }
    bulletDepth = _root.game.getNextHighestDepth();
    bulletName = ("electricbullet" + bulletDepth);
    bullet = _root.game.attachMovie("electricbullet", bulletName, bulletDepth);
    owner.swapDepths(bullet);
    bullet.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet._x = bullet.x;
    bullet._y = bullet.y;
    bullet._xscale = (100 * (_root.SCALE / 50));
    bullet._yscale = (100 * (_root.SCALE / 50));
    bullet.xSpeed = (((Math.cos((((owner._rotation - 95) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.ySpeed = (((Math.sin((((owner._rotation - 95) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet.lifetime = BULLETLIFETIME;
    bullet.deadly = BULLETDEADLY;
    bullet.owner = owner;
    bullet2Depth = _root.game.getNextHighestDepth();
    bullet2Name = ("electricbullet" + bullet2Depth);
    bullet2 = _root.game.attachMovie("electricbullet", bullet2Name, bullet2Depth);
    owner.swapDepths(bullet2);
    bullet2.x = (owner._x + (((Math.cos((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet2.y = (owner._y + (((Math.sin((((owner._rotation - 90) * 3.141593) / 180)) * SCALE) * 4.5) / 16));
    bullet2._x = bullet2.x;
    bullet2._y = bullet2.y;
    bullet2._xscale = (100 * (_root.SCALE / 50));
    bullet2._yscale = (100 * (_root.SCALE / 50));
    bullet2.xSpeed = (((Math.cos((((owner._rotation - 85) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet2.ySpeed = (((Math.sin((((owner._rotation - 85) * 3.141593) / 180)) * BULLETSPEED) / BULLETHITCHECKINTERVALS) * (_root.SCALE / 50));
    bullet2.lifetime = BULLETLIFETIME;
    bullet2.deadly = BULLETDEADLY;
    bullet2.owner = owner;
    bullet.firstBullet = bullet;
    bullet.lastBullet = bullet2;
    bullet2.firstBullet = bullet;
    bullet2.lastBullet = bullet2;
    owner.electricReady = false;
    sparkDepth = _root.game.getNextHighestDepth();
    sparkName = ("spark" + sparkDepth);
    spark = _root.game.createEmptyMovieClip(sparkName, sparkDepth);
    spark._x = 0;
    spark._y = 0;
    spark.points = new Array();
    spark.waveCounter = 0;
    bullet.sparkMC = spark;
    bullet2.sparkMC = spark;
}
function spawnCrate(pos, scale) {
    if ((_root.settingsActiveWeapons.length == 0)) {
        return;
    }
    _root.numberOfCrates = (_root.numberOfCrates + 1);
    if (_root.soundOn) {
        _root.soundCrate.start();
    }
    _reg4 = _root.game.mazebg.attachMovie("crate", ((("crate" + _root.reachable[pos].x) + "-") + _root.reachable[pos].y), _root.game.mazebg.getNextHighestDepth());
    _reg4._x = ((_root.reachable[pos].x + 0.5) * scale);
    _reg4._y = ((_root.reachable[pos].y + 0.5) * scale);
    _reg4.targetScale = (scale * 1.5);
    _reg4._rotation = ((Math.random() * 90) - 45);
    _reg4._xscale = 0;
    _reg4._yscale = 0;
    _reg4.scaleSpeed = (scale / 5);
    _reg4.scaleSpeedDiff = (scale / 20);
    _reg4.landed = false;
    _reg3 = 0;
L_00460:
    if ((_reg3 < _root.NUMBEROFPUFFCLOUDS)) {
        _root.game.mazebg.createEmptyMovieClip(((("puff" + _root.numberOfCrates) + "-") + _reg3), _root.game.mazebg.getNextHighestDepth());
        s = _root.game.mazebg[((("puff" + _root.numberOfCrates) + "-") + _reg3)];
        s.lineStyle((15 * (_root.SCALE / 50)), (8947848 + (Math.random() * 16777215)), (40 + random(20)));
        s.moveTo(0, 0);
        s.lineTo(0, 1);
        s.xspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.yspeed = (((Math.random() * 2) - 1) * (_root.SCALE / 50));
        s.x = ((_reg4._x + (s.xspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s.y = ((_reg4._y + (s.yspeed * ((Math.random() * 3) + 1))) + (((Math.random() * 2) - 1) * (_root.SCALE / 50)));
        s._x = s.x;
        s._y = s.y;
        s.onEnterFrame = function() {
            if (_root.frozen) {
                return;
            }
            this._xscale = (this._xscale + 2);
            this._yscale = (this._yscale + 2);
            this._alpha = (this._alpha - (8 - (Math.random() * 5)));
            this.xspeed = (this.xspeed * 0.85);
            this.yspeed = (this.yspeed * 0.85);
            this.x = (this.x + this.xspeed);
            this.y = (this.y + this.yspeed);
            this._x = this.x;
            this._y = this.y;
            if ((this._alpha <= 0)) {
                this.removeMovieClip();
            }
        };
        _reg3 = (_reg3 + 1);
        goto L_00460;
    }
    weapon = random(_root.settingsActiveWeapons.length);
    _reg4.gotoAndStop(_root.settingsActiveWeapons[weapon]);
    _reg4.weapon = _root.settingsActiveWeapons[weapon];
    _reg4.pos = pos;
    _root.reachable[pos].used = true;
}
function addAimer(owner) {
    aimerDepth = _root.game.getNextHighestDepth();
    aimerName = ("aimer" + aimerDepth);
    aimer = _root.game.attachMovie("aimer", aimerName, aimerDepth);
    owner.swapDepths(aimer);
    aimer.owner = owner;
    aimer.aimerColor = owner.turretColor;
    return aimer;
}
function addShield(owner) {
    shieldDepth = _root.game.getNextHighestDepth();
    shieldName = ("shield" + shieldDepth);
    shield = _root.game.attachMovie("shield", shieldName, shieldDepth);
    shield.owner = owner;
    shield.shieldColor = owner.baseColor;
    shield.targetSize = SHIELDSIZE;
    return shield;
}
function addElToro(owner) {
    elToroDepth = _root.game.getNextHighestDepth();
    elToroName = ("elToro" + elToroDepth);
    elToro = _root.game.attachMovie("elToro", elToroName, elToroDepth);
    elToro.owner = owner;
    elToro.myColor = owner.baseColor;
    elToro.charging = false;
    return elToro;
}
function setupBattle() {
    _root.player1ScoreBoard.score.text = _root.player1ScoreBoard.score.text;
    _root.player2ScoreBoard.score.text = _root.player2ScoreBoard.score.text;
    _root.player3ScoreBoard.score.text = _root.player3ScoreBoard.score.text;
    _reg8 = 70.8;
    if ((_root.TANKS == 2)) {
        _root.player1ScoreBoard.score.autoSize = "left";
        _root.player1ScoreBoard.score._x = ((_reg8 / 2) - 5);
        _root.player1ScoreBoard._x = ((MOVIEWIDTH / 2) - 150);
        _root.player1ScoreBoard._y = (MOVIEHEIGHT - 25);
        if (_root.loginInfo.actualRankedPlayers[0]) {
            _root.player1ScoreBoard.username.autoSize = "center";
            _root.player1ScoreBoard.username.text = _root.loginInfo.p1n;
        } else {
            _root.player1ScoreBoard.username.text = "";
        }
        _root.player2ScoreBoard.score.autoSize = "right";
        _root.player2ScoreBoard.tankIcon._xscale = -100;
        if (firstSetup) {
            _root.player2ScoreBoard.score._x = ((((0 - _reg8) / 2) - 18.5) - _root.player2ScoreBoard.score._width);
        }
        _root.player2ScoreBoard._x = ((MOVIEWIDTH / 2) + 190);
        _root.player2ScoreBoard._y = (MOVIEHEIGHT - 25);
        if (_root.loginInfo.actualRankedPlayers[1]) {
            _root.player2ScoreBoard.username.autoSize = "center";
            _root.player2ScoreBoard.username.text = _root.loginInfo.p2n;
        } else {
            _root.player2ScoreBoard.username.text = "";
        }
        _root.player3ScoreBoard._visible = false;
    } else {
        if ((_root.TANKS == 3)) {
            _root.player1ScoreBoard.score.autoSize = "left";
            _root.player1ScoreBoard.score._x = ((_reg8 / 2) - 5);
            _root.player1ScoreBoard._x = ((MOVIEWIDTH / 2) - 180);
            _root.player1ScoreBoard._y = (MOVIEHEIGHT - 25);
            if (_root.loginInfo.actualRankedPlayers[0]) {
                _root.player1ScoreBoard.username.autoSize = "center";
                _root.player1ScoreBoard.username.text = _root.loginInfo.p1n;
            } else {
                _root.player1ScoreBoard.username.text = "";
            }
            _root.player2ScoreBoard.score.autoSize = "left";
            _root.player2ScoreBoard.score._x = ((_reg8 / 2) - 5);
            _root.player2ScoreBoard._x = (MOVIEWIDTH / 2);
            _root.player2ScoreBoard._y = (MOVIEHEIGHT - 25);
            if (_root.loginInfo.actualRankedPlayers[1]) {
                _root.player2ScoreBoard.username.autoSize = "center";
                _root.player2ScoreBoard.username.text = _root.loginInfo.p2n;
            } else {
                _root.player2ScoreBoard.username.text = "";
            }
            _root.player3ScoreBoard.score.autoSize = "right";
            _root.player3ScoreBoard.tankIcon._xscale = -100;
            if (firstSetup) {
                _root.player3ScoreBoard.score._x = ((((0 - _reg8) / 2) - 18.5) - _root.player3ScoreBoard.score._width);
            }
            _root.player3ScoreBoard._x = ((MOVIEWIDTH / 2) + 220);
            _root.player3ScoreBoard._y = (MOVIEHEIGHT - 25);
            if (_root.loginInfo.actualRankedPlayers[2]) {
                _root.player3ScoreBoard.username.autoSize = "center";
                _root.player3ScoreBoard.username.text = _root.loginInfo.p3n;
            } else {
                _root.player3ScoreBoard.username.text = "";
            }
        }
    }
    if (firstSetup) {
        _reg2 = 0;
    L_01611:
        if ((_reg2 < TANKS)) {
            _reg10 = undefined;
            _reg3 = _root[(("player" + (_reg2 + 1)) + "ScoreBoard")].tankIcon;
            _reg3.gotoAndStop(1);
            _reg3.setup(_root.loginInfo[(("p" + (_reg2 + 1)) + "turc")], _root.loginInfo[(("p" + (_reg2 + 1)) + "trac")], 0, 0, _root.loginInfo[(("p" + (_reg2 + 1)) + "ta")], _root.loginInfo[(("p" + (_reg2 + 1)) + "bara")], _root.loginInfo[(("p" + (_reg2 + 1)) + "fa")], _root.loginInfo[(("p" + (_reg2 + 1)) + "baca")], _root.loginInfo[(("p" + (_reg2 + 1)) + "bad")]);
            _reg2 = (_reg2 + 1);
            goto L_01611;
        }
    }
    if (_root.settingsPanelRequested) {
        openSettingsPanel();
        aliveCount = TANKS;
        return;
    }
    _root.createEmptyMovieClip("game", 0);
    _reg4 = new Array(TANKS);
    _root.reachable = new Array();
    _reg7 = new Array();
    if (_root.settingsPlayRandomMazes) {
        _reg7.push({f: setupStandardMaze, arg1: _reg4});
    }
    if (_root.settingsPlayMyCustomMazes) {
        _reg7.push({f: setupCustomMaze, arg1: myMazesFetcher, arg2: _reg4});
    }
    if (_root.settingsPlayOtherCustomMazes) {
        _reg7.push({f: setupCustomMaze, arg1: otherPeoplesMazesFetcher, arg2: _reg4});
    }
    _reg13 = Math.floor((Math.random() * _reg7.length));
    if ((_reg7.length == 0)) {
        setupStandardMaze(_reg4);
    } else {
        _reg7[_reg13].f(_reg7[_reg13].arg1, _reg7[_reg13].arg2);
    }
    _reg2 = 0;
L_02425:
    if ((_reg2 < TANKS)) {
        deployTank(_reg4[_reg2], _reg2, SCALE);
        _reg2 = (_reg2 + 1);
        goto L_02425;
    }
    _reg16 = Math.floor((maze.length * SCALE));
    _reg15 = Math.floor((maze[0].length * SCALE));
    _reg11 = Math.floor((SCALE / 16));
    _reg9 = 1;
    _reg12 = ((_reg16 + (2 * _reg11)) + (2 * _reg9));
    _reg14 = ((_reg15 + (2 * _reg11)) + (2 * _reg9));
    if ((_reg12 > MOVIEWIDTH)) {
        _reg12 = MOVIEWIDTH;
    }
    if ((_reg14 > (MOVIEHEIGHT - HEIGHTTOBOTTOM))) {
        _reg14 = (MOVIEHEIGHT - HEIGHTTOBOTTOM);
    }
    gameX = (((10 + _reg11) + _reg9) + Math.floor(((MOVIEWIDTH / 2) - (_reg12 / 2))));
    gameY = ((10 + _reg11) + _reg9);
    _root.game._x = gameX;
    _root.game._y = gameY;
    aliveCount = TANKS;
    firstSetup = false;
    distancesForMaze = new Array(maze.length);
    _reg2 = 0;
L_02952:
    if ((_reg2 < distancesForMaze.length)) {
        distancesForMaze[_reg2] = new Array(maze[_reg2].length);
        _reg2 = (_reg2 + 1);
        goto L_02952;
    }
    _reg2 = 0;
L_03046:
    if ((_reg2 < reachable.length)) {
        distancesForMaze[reachable[_reg2].x][reachable[_reg2].y] = calcDistances(maze, reachable[_reg2].x, reachable[_reg2].y);
        _reg2 = (_reg2 + 1);
        goto L_03046;
    }
    tankFields = new Array(_root.TANKS);
    _reg2 = 0;
L_03227:
    if ((_reg2 < _root.TANKS)) {
        tankFields[_reg2] = {x: _reg4[_reg2].x, y: _reg4[_reg2].y};
        _reg2 = (_reg2 + 1);
        goto L_03227;
    }
    deadEnds = findDeadEnds(maze, reachable);
}
function setupStandardMaze(tanks) {
    if ((_root.reachable.length < (2 * TANKS))) {
        WIDTH = (Math.floor(random(9)) + 4);
        HEIGHT = (Math.floor(random(7)) + 4);
        SCALE = Math.min(((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125)), (MOVIEWIDTH / (WIDTH + 0.125)));
        maze = createMaze(WIDTH, HEIGHT);
        tanks[0] = {x: Math.floor((Math.random() * WIDTH)), y: Math.floor((Math.random() * HEIGHT))};
        _root.reachable = calcReachable(maze, tanks[0].x, tanks[0].y);
        goto L_00000;
    }
    _root.reachable[0].used = true;
    _reg3 = 1;
L_00458:
    if ((_reg3 < TANKS)) {
        _reg2 = Math.floor((Math.random() * _root.reachable.length));
        if ((_root.reachable[_reg2].used != true)) {
            tanks[_reg3] = {x: _root.reachable[_reg2].x, y: _root.reachable[_reg2].y};
            _root.reachable[_reg2].used = true;
        } else {
            _reg3 = (_reg3 - 1);
        }
        _reg3 = (_reg3 + 1);
        goto L_00458;
    }
    _reg3 = 0;
L_00701:
    if ((_reg3 < _root.reachable.length)) {
        _root.reachable[_reg3].used = false;
        _reg3 = (_reg3 + 1);
        goto L_00701;
    }
    _root.numberOfCrates = 0;
    drawMaze(maze, SCALE);
}
function setupCustomMaze(fetcher, tanks) {
    maze = fetcher.createMaze();
    if ((maze == undefined)) {
        setupStandardMaze(tanks);
        if (!(_root.settingsPlayRandomMazes)) {
            displayErrorSign();
        }
        return;
    }
    WIDTH = maze.length;
    HEIGHT = maze[0].length;
    SCALE = Math.min(((MOVIEHEIGHT - HEIGHTTOBOTTOM) / (HEIGHT + 0.125)), (MOVIEWIDTH / (WIDTH + 0.125)));
    _reg3 = fetcher.getSpawnPoints();
    _reg11 = fetcher.getGrounds();
    _reg6 = 0;
L_00283:
    if ((_reg3.length > 0)) {
        _reg5 = Math.floor((Math.random() * _reg3.length));
        tanks[_reg6] = {x: _reg3[_reg5].x, y: _reg3[_reg5].y};
        _reg6 = (_reg6 + 1);
        _reg3.splice(_reg5, 1);
        goto L_00283;
    }
    if ((_reg6 == 0)) {
        _reg2 = Math.floor((Math.random() * _reg11.length));
        tanks[0] = {x: _reg11[_reg2].x, y: _reg11[_reg2].y};
        _reg6 = (_reg6 + 1);
    }
    _root.reachable = calcReachable(maze, tanks[0].x, tanks[0].y);
    _root.reachable[0].used = true;
    _reg4 = 1;
L_00693:
    if ((_reg4 < _reg6)) {
        _root.reachable[_root.reachableIndex[tanks[_reg4].x][tanks[_reg4].y]].used = true;
        _reg4 = (_reg4 + 1);
        goto L_00693;
    }
    _reg4 = _reg6;
L_00790:
    if ((_reg4 < TANKS)) {
        _reg2 = Math.floor((Math.random() * _root.reachable.length));
        if ((_root.reachable[_reg2].used != true)) {
            tanks[_reg4] = {x: _root.reachable[_reg2].x, y: _root.reachable[_reg2].y};
            _root.reachable[_reg2].used = true;
        } else {
            _reg4 = (_reg4 - 1);
        }
        _reg4 = (_reg4 + 1);
        goto L_00790;
    }
    _root.crateSpawnPoints = fetcher.getCrateSpawnPoints();
    _reg4 = 0;
L_01057:
    if ((_reg4 < _root.reachable.length)) {
        _root.reachable[_reg4].used = false;
        _reg4 = (_reg4 + 1);
        goto L_01057;
    }
    _root.numberOfCrates = 0;
    drawMaze(maze, SCALE);
    mazeTitle.text = fetcher.getTitle();
    mazeCreatedBy.text = ("by " + fetcher.getCreator());
    mazeTitle._visible = true;
    mazeCreatedBy._visible = true;
}
function cleanUpBattle() {
    _root.game.removeMovieClip();
    _root.scopeCross.removeMovieClip();
    _root.scopeCircle.removeMovieClip();
    mazeTitle._visible = false;
    mazeCreatedBy._visible = false;
}
function registerHit(owner, victim) {
    if ((victim.username == _root.AIName)) {
        consecutiveLaikaKills = (consecutiveLaikaKills + 1);
    } else {
        consecutiveLaikaKills = 0;
    }
    if ((consecutiveLaikaKills == 10)) {
        if (_root.loginInfo.actualRankedPlayers[0]) {
            unlockAchievement(28, _root.loginInfo.p1n, _root.loginInfo.k);
        }
    }
    if ((consecutiveLaikaKills == 25)) {
        if (_root.loginInfo.actualRankedPlayers[0]) {
            unlockAchievement(35, _root.loginInfo.p1n, _root.loginInfo.k);
        }
    }
    if ((((victim.username == _root.AIName) && (owner.username != _root.AIName)) && (victim.bulletsFired == _root.settingsMaxBullets))) {
        if (_root.loginInfo.actualRankedPlayers[0]) {
            unlockAchievement(34, _root.loginInfo.p1n, _root.loginInfo.k);
        }
    }
    if (((owner != victim) && (owner.username != _root.AIName))) {
        if (_root.loginInfo.actualRankedPlayers[owner.playerNumber]) {
            multipleAchievementProgress(Array(29, 30, 31), 1, owner.username, _root.loginInfo.k);
        }
    }
    if ((_root.AIEnabled && (victim.username == _root.AIName))) {
        _root.laika.growl();
    } else {
        if ((_root.AIEnabled && (victim.username != _root.AIName))) {
            _root.laika.scoff();
        }
    }
    unsentScraps = (unsentScraps + 1);
    outgoingLc.send("lcStats", "scrapOne");
    if (_root.loginInfo.rankedMatch) {
        unsentKills[unsentKills.length] = new Array(owner.username, victim.username);
        _reg4 = "";
        if ((owner != victim)) {
            _reg4 = (_reg4 + (("javascript: updateScore('" + owner.username.toLowerCase()) + "-kills', 1);"));
        }
        _reg4 = (_reg4 + (("javascript: updateScore('" + victim.username.toLowerCase()) + "-deaths', 1);"));
        _reg4 = (_reg4 + "javascript: setDataUploaded(false); void( 0 );");
        if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_00959;
    }
}
function assignPoints() {
    _reg5 = 0;
    _reg6 = 0;
    _reg2 = 0;
L_00051:
    if ((_reg2 < _root.TANKS)) {
        if (!(_root.game[("tank" + _reg2)].alive)) {
            _reg5 = (_reg5 + Math.max(1, _root.loginInfo[(("p" + (_reg2 + 1)) + "e")]));
        } else {
            if ((_root.loginInfo.actualRankedPlayers[_reg2] && _root.game[("tank" + _reg2)].mouseTank)) {
                achievementProgress(32, 1, _root.game[("tank" + _reg2)].username, _root.loginInfo.k);
            }
            _reg6 = Math.max(1, _root.loginInfo[(("p" + (_reg2 + 1)) + "e")]);
        }
        _reg2 = (_reg2 + 1);
        goto L_00051;
    }
    _reg4 = Math.round(Math.min(20, Math.max(1, (10 + ((_reg5 - _reg6) / 100)))));
    _reg3 = "";
    _reg2 = 0;
L_00472:
    if ((_reg2 < _root.TANKS)) {
        if (_root.game[("tank" + _reg2)].alive) {
            _root.game[("tank" + _reg2)].scoreboard.add(1);
            if (_root.loginInfo.actualRankedPlayers[_reg2]) {
                _reg3 = (_reg3 + (((((("javascript: updateMultipleScores('" + _root.loginInfo[(("p" + (_reg2 + 1)) + "n")].toLowerCase()) + "-score', 1, '") + _root.loginInfo[(("p" + (_reg2 + 1)) + "n")].toLowerCase()) + "-experience', ") + _reg4) + ");"));
                if ((_root.loginInfo[(("p" + (_reg2 + 1)) + "n")] != "Laika")) {
                    _root.loginInfo[(("p" + (_reg2 + 1)) + "e")] = (Number(_root.loginInfo[(("p" + (_reg2 + 1)) + "e")]) + _reg4);
                }
                unsentVictories[unsentVictories.length] = new Array(_root.loginInfo[(("p" + (_reg2 + 1)) + "n")], _reg4);
                _reg3 = (_reg3 + (("javascript: updateScoreWithinBrackets('" + _root.loginInfo[(("p" + (_reg2 + 1)) + "n")].toLowerCase()) + "-weeklyScore', 1);"));
            }
        }
        _reg2 = (_reg2 + 1);
        goto L_00472;
    }
    if ((_reg3 != "")) {
        _reg3 = (_reg3 + "javascript: setDataUploaded(false);");
        _reg3 = (_reg3 + " void ( 0 );");
        if (!((!(DEBUG) && !(OTHER_HOST)))) goto L_01043;
    }
}
function openSettingsPanel() {
    _root.settingsPanelRequested = false;
    _root.frozen = true;
    _root.settings.gotoAndStop((1 + _root.settingsPanelRequested));
    _reg3 = _root.attachMovie("settingsPanel", ("settingsPanel" + _root.getNextHighestDepth()), _root.getNextHighestDepth());
    _reg3._x = (Stage.width / 2);
    _reg3._y = (Stage.height / 2);
    _reg3._xscale = 0;
    _reg3._yscale = 0;
    _reg2 = 0;
L_00223:
    if ((_reg2 < _root.settingsActiveWeapons.length)) {
        _reg4 = _root.settingsActiveWeapons[_reg2];
        _reg3[(_reg4 + "Slider")].activate = true;
        _reg2 = (_reg2 + 1);
        goto L_00223;
    }
    _reg3.randomMazeSlider.activate = _root.settingsPlayRandomMazes;
    _reg3.myOwnMazeSlider.activate = _root.settingsPlayMyCustomMazes;
    _reg3.othersMazeSlider.activate = _root.settingsPlayOtherCustomMazes;
    _reg3.newMouseControlSlider.activate = _root.settingsUseNewMouseControl;
    _reg3.smoothCollisionSlider.activate = _root.settingsUseSmoothCollision;
    _reg3.wasMouseShowing = Mouse.show();
    if (!(_reg3.wasMouseShowing)) {
        _root.scopeCross._alpha = 0;
        _root.scopeCircle._alpha = 0;
    }
}
function displayErrorSign() {
    _reg3 = _root.attachMovie("serverInfo", ("serverInfo" + _root.getNextHighestDepth()), _root.getNextHighestDepth(), {lifetime: 25});
    _reg3._x = 30;
    _reg3._y = 30;
    _reg3._alpha = -100;
    _reg3.gotoAndStop(2);
    _reg3.onEnterFrame = function() {
        if ((this._alpha >= 100)) {
            this.lifetime = (this.lifetime - 1);
        }
        if ((this.lifetime == 0)) {
            this._alpha = (this._alpha - 10);
        } else {
            if ((this._alpha < 100)) {
                this._alpha = (this._alpha + 10);
            }
        }
        if (((this.lifetime == 0) && (this._alpha <= 0))) {
            this.removeMovieClip();
        }
    };
}
function recordFrame() {
    _reg3 = {};
    _reg2 = 0;
L_00035:
    if ((_reg2 < _root.TANKS)) {
        if (_root.game[("tank" + _reg2)].alive) {
            _reg3[("tank" + _reg2)] = {};
            _reg3[("tank" + _reg2)]._x = _root.game[("tank" + _reg2)]._x;
            _reg3[("tank" + _reg2)]._y = _root.game[("tank" + _reg2)]._y;
            _reg3[("tank" + _reg2)]._rotation = _root.game[("tank" + _reg2)]._rotation;
            _reg3[("tank" + _reg2)]._playing = _root.game[("tank" + _reg2)]._playing;
            _reg3[("tank" + _reg2)]._currentframe = _root.game[("tank" + _reg2)]._currentframe;
            _reg3[("tank" + _reg2)]._linkage = _root.game[("tank" + _reg2)]._linkage;
            /* for-in enumerate */ __enum = _root.game[("tank" + _reg2)];
            /* expr */ null;
        L_00352:
            _reg0 = undefined;
            if ((0 != null)) {
                _reg5 = _reg0;
                _reg3[("tank" + _reg2)][_reg5] = _root.game[("tank" + _reg2)][_reg5];
                goto L_00352;
            }
        }
        _reg2 = (_reg2 + 1);
        goto L_00035;
    }
    _reg6 = new Array();
    /* for-in enumerate */ __enum = _root.game;
    /* expr */ null;
L_00463:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg7 = _reg0;
        if ((substring(_reg7, 0, 6) == "bullet")) {
            _reg4 = {};
            _reg4._x = _root.game[_reg7]._x;
            _reg4._y = _root.game[_reg7]._y;
            _reg6.push(_reg4);
        }
        goto L_00463;
    }
    _reg3.bullets = _reg6;
    return _reg3;
}
function playFrame(frame) {
    /* for-in enumerate */ __enum = frame;
    /* expr */ null;
L_00006:
    _reg0 = undefined;
    if ((0 != null)) {
        _reg4 = _reg0;
        if ((substring(_reg4, 0, 4) == "tank")) {
            _root.game[_reg4].x = frame[_reg4]._x;
            _root.game[_reg4].y = frame[_reg4]._y;
            _root.game[_reg4].oldRot = frame[_reg4]._rotation;
            _root.game[_reg4]._rotation = frame[_reg4]._rotation;
            _root.game[_reg4].gotoAndStop(frame[_reg4]._currentframe);
            if (frame[_reg4]._playing) {
                _root.game[_reg4].play();
            }
            /* for-in enumerate */ __enum = frame[_reg4];
            /* expr */ null;
        L_00288:
            _reg0 = undefined;
            if ((0 != null)) {
                _reg3 = _reg0;
                _root.game[_reg4][_reg3] = frame[_reg4][_reg3];
                goto L_00288;
            }
        }
        goto L_00006;
    }
}
stop();
MOVIEWIDTH = 692;
MOVIEHEIGHT = 480;
HEIGHTTOBOTTOM = 80;
STARTWEAPON = "bullet";
BULLETSPEED = 4.5;
BULLETLIFETIME = 250;
LASERSPEED = 70;
LASERLIFETIME = 8;
AIMERLENGTH = 200;
FRAGSPEED = 4.5;
FRAGLIFETIME = 250;
DEATHRAYLIFETIME = 30;
HOMINGSPEED = 4.5;
HOMINGLIFETIME = 250;
MINESPEED = 5.5;
REMOTESPEED = 4.5;
REMOTETURNSPEED = 15;
REMOTELIFETIME = 250;
GATLINGSPEED = 5.5;
GATLINGLIFETIME = 125;
GATLINGBULLETS = 20;
if (DEBUG) {
    CRATESPAWNTIMEBASE = 0;
    CRATESPAWNTIMERANDOM = 0;
    CRATESPAWNMAZESIZESCALE = 2000;
} else {
    CRATESPAWNTIMEBASE = 350;
    CRATESPAWNTIMERANDOM = 200;
    CRATESPAWNMAZESIZESCALE = 2000;
}
BULLETHITCHECKINTERVALS = 7;
LASERHITCHECKINTERVALS = 70;
AIMERHITCHECKINTERVALS = 100;
FRAGHITCHECKINTERVALS = 7;
HOMINGHITCHECKINTERVALS = 5;
MINEHITCHECKINTERVALS = 4;
REMOTEHITCHECKINTERVALS = 5;
GATLINGHITCHECKINTERVALS = 7;
BULLETDEADLY = 0;
LASERDEADLY = 7;
AIMERACTIVE = 7;
FRAGDEADLY = 0;
DEATHRAYDEADLY = 0;
HOMINGDEADLY = 0;
MINEDEADLY = 20;
REMOTEDEADLY = 0;
GATLINGDEADLY = 2;
NUMBEROFFRAGMENTS = 8;
NUMBEROFSMOKECLOUDS = 10;
NUMBEROFPUFFCLOUDS = 0;
NUMBEROFDUSTCLOUDS = 20;
NUMBEROFFRAMESBEFOREEND = 125;
NUMBEROFFRAMESFROZEN = 50;
NUMBEROFFRAMESBEFORERESET = 5;
FRAGFRAGMENTS = 40;
FRAGSMOKECLOUDS = 10;
FRAGLEVELS = 1;
GATLINGSPINSPEED = 10;
DEATHRAYWARMUPTIME = 15;
HOMINGSTARTUPTIME = 50;
HOMINGSMOKECLOUDS = 5;
MINEHIDETIME = 0;
MINENUMBER = 3;
MINEFRAGMENTS = 40;
MINESMOKECLOUDS = 10;
MINEDETONATETIME = 6;
REMOTESMOKECLOUDS = 5;
REMOTESIGNALSIZE = 70;
ELTOROCHARGETIME = 10;
ELTOROSNORTTIME = 5;
ELTORONUMBEROFSNORTS = 15;
ELTORORUNTIME = 15;
ELTOROSIZE = 5;
SHIELDSIZE = 70;
MAXSHAKE = 8;
aliveCount = 0;
endCount = -1;
resetCount = -1;
frozen = false;
shake = 0;
_reg0 = 0;
gameY = _reg0;
gameX = _reg0;
MAXDEADENDPENALTY = 5;
consecutiveLaikaKills = 0;
crateTimer = ((CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM)) * _root.settingsCrateSpawnModifier);
var outgoingLc = new LocalConnection();
var firstSetup = true;
var distancesForMaze;
var tankFields;
mazeTitle._visible = false;
mazeCreatedBy._visible = false;
if (_root.AIEnabled) {
    settingsActiveWeapons = new Array("laser");
}
var unsentKills = new Array();
var unsentVictories = new Array();
var unsentRoundsCompleted = 0;
var unsentScraps = 0;
setupBattle();
if (_root.AIEnabled) {
    var laika = _root.attachMovie("Laika", "Laika", _root.getNextHighestDepth());
    _root.player2ScoreBoard.swapDepths(_root.getNextHighestDepth());
    laika._x = 530;
    laika._y = 422;
    laika._xscale = -40;
    laika._yscale = 40;
    laika.eyeAnimation = 0;
    laika.headRotationAnimation = 0;
    laika.headBobbingAnimation = 0;
    laika.headY = laika.head._y;
    laika.neckAY = laika.neckA._y;
    laika.neckBY = laika.neckB._y;
    laika.cylinderY = laika.cylinder._y;
    laika.targetHeadRotationAnimation = 0;
    laika.targetHeadBobbingAnimation = 0;
    laika.animationCounter = 0;
    laika.animation = "idle";
    laika.onEnterFrame = function() {
        _reg0 = this.animation;
        if ((_reg0 !== "idle")) {
            if ((_reg0 === "growl")) goto L_00148;
            if ((_reg0 === "scoff")) goto L_00340;
        } else {
            this.targetHeadRotationAnimation = 0;
            this.targetHeadBobbingAnimation = this.animationCounter;
            this.head.gotoAndStop(1);
            this.headOutline.gotoAndStop(1);
            goto L_00487;
            this.targetHeadRotationAnimation = (1.570796 + (Math.random() * 1));
            this.targetHeadBobbingAnimation = (1.570796 + (Math.random() * 1));
            this.head.gotoAndStop(3);
            this.headOutline.gotoAndStop(3);
            if ((this.animationCounter > 4)) {
                this.idle();
            }
            goto L_00487;
            this.targetHeadRotationAnimation = 1.570796;
            this.targetHeadBobbingAnimation = (1.570796 + (this.animationCounter * 10));
            this.head.gotoAndStop(2);
            this.headOutline.gotoAndStop(2);
            if ((this.animationCounter > 3)) {
                this.idle();
            }
        }
        this.animationCounter = (this.animationCounter + 0.1);
        if ((random(30) == 0)) {
            this.eyeAnimation = random(3);
        }
        if ((this.eyeAnimation > 0)) {
            this.eyeAnimation = (this.eyeAnimation - 1);
            this.head.eye._visible = false;
        } else {
            this.head.eye._visible = true;
        }
        this.headRotationAnimation = (this.headRotationAnimation + ((this.targetHeadRotationAnimation - this.headRotationAnimation) * 0.3));
        this.headBobbingAnimation = (this.headBobbingAnimation + ((this.targetHeadBobbingAnimation - this.headBobbingAnimation) * 0.3));
        t = Math.sin(this.headRotationAnimation);
        t2 = Math.sin(this.headBobbingAnimation);
        this.head._rotation = (10 * t);
        this.head._y = (this.headY + (2 * t2));
        this.headOutline._rotation = this.head._rotation;
        this.headOutline._y = this.head._y;
        this.neckA._rotation = (4 * t);
        this.neckA._y = (this.neckAY + (3 * t2));
        this.neckAOutline._rotation = this.neckA._rotation;
        this.neckAOutline._y = this.neckA._y;
        this.neckB._rotation = (-2 * t);
        this.neckB._y = (this.neckBY + (4 * t2));
        this.neckBOutline._rotation = this.neckB._rotation;
        this.neckBOutline._y = this.neckB._y;
        this.cylinder._rotation = (3 * t);
        this.cylinder._y = (this.cylinderY + (4 * t2));
    };
    laika.idle = function() {
        this.animation = "idle";
    L_00012:
        if ((this.targetHeadRotationAnimation > 6.283185)) {
            this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
            this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
            goto L_00012;
        }
    L_00101:
        if ((this.targetHeadBobbingAnimation > 6.283185)) {
            this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
            this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
            goto L_00101;
        }
        this.animationCounter = 0;
    };
    laika.growl = function() {
        this.animation = "growl";
    L_00012:
        if ((this.targetHeadRotationAnimation > 6.283185)) {
            this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
            this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
            goto L_00012;
        }
    L_00101:
        if ((this.targetHeadBobbingAnimation > 6.283185)) {
            this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
            this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
            goto L_00101;
        }
        this.animationCounter = 0;
    };
    laika.scoff = function() {
        this.animation = "scoff";
    L_00012:
        if ((this.targetHeadRotationAnimation > 6.283185)) {
            this.targetHeadRotationAnimation = (this.targetHeadRotationAnimation - 6.283185);
            this.headRotationAnimation = (this.headRotationAnimation - 6.283185);
            goto L_00012;
        }
    L_00101:
        if ((this.targetHeadBobbingAnimation > 6.283185)) {
            this.targetHeadBobbingAnimation = (this.targetHeadBobbingAnimation - 6.283185);
            this.headBobbingAnimation = (this.headBobbingAnimation - 6.283185);
            goto L_00101;
        }
        this.animationCounter = 0;
    };
}
serverInfoRotation = 0;
serverInfoQueue = new Array();
var frames = new Array();
_root.onEnterFrame = function() {
    _root.serverInfoRotation = (_root.serverInfoRotation + 4);
    if ((_root.serverInfoRotation > 360)) {
        _root.serverInfoRotation = (_root.serverInfoRotation - 360);
    }
    if (((serverInfoQueue[0] != undefined) && !(serverInfoQueue[0].variablesLoaded))) {
        serverInfoQueue[0].variablesLoaded = true;
        serverInfoQueue[0].loadVariables(serverInfoQueue[0].loadVariablesString, "POST");
    }
    if ((_root.scrapyard != undefined)) {
        outgoingLc.send("lcStats", "updateScrapyard", _root.scrapyard);
        _root.scrapyard = undefined;
    }
    _reg2 = 0;
L_00315:
    if ((_reg2 < _root.TANKS)) {
        _reg8 = Math.floor((_root.game[("tank" + _reg2)]._x / _root.SCALE));
        _reg7 = Math.floor((_root.game[("tank" + _reg2)]._y / _root.SCALE));
        tankFields[_reg2] = {x: _reg8, y: _reg7};
        _reg2 = (_reg2 + 1);
        goto L_00315;
    }
    if (!(frozen)) {
        crateTimer = (crateTimer - 1);
    }
    if ((!(frozen) && (crateTimer <= 0))) {
        crateTimer = (((CRATESPAWNTIMEBASE + random(CRATESPAWNTIMERANDOM)) + (CRATESPAWNMAZESIZESCALE / _root.reachable.length)) * _root.settingsCrateSpawnModifier);
        pos = 0;
        _reg5 = true;
        _reg9 = -1;
        _reg12 = false;
        if ((_root.numberOfCrates >= _root.settingsMaxCrates)) {
            _reg12 = true;
        }
    L_00690:
        if ((((_root.reachable[pos].used || _reg5) && (_reg9 < 5)) && !(_reg12))) {
            if ((_root.crateSpawnPoints.length > 0)) {
                _reg6 = _root.crateSpawnPoints[random(_root.crateSpawnPoints.length)];
                pos = _root.reachableIndex[_reg6.x][_reg6.y];
            } else {
                pos = random(_root.reachable.length);
            }
            _reg5 = false;
            _reg9 = (_reg9 + 1);
            if ((pos == undefined)) {
                _reg5 = true;
                goto L_00690;
            }
            _reg2 = 0;
        L_00956:
            if ((_reg2 < _root.TANKS)) {
                _reg3 = Math.floor((_root.game[("tank" + _reg2)].x / SCALE));
                _reg4 = Math.floor((_root.game[("tank" + _reg2)].y / SCALE));
                if ((((Math.abs((_root.reachable[pos].x - _reg3)) + Math.abs((_root.reachable[pos].y - _reg4))) <= 1) && _root.game[("tank" + _reg2)].alive)) {
                    _reg5 = true;
                }
                _reg2 = (_reg2 + 1);
                goto L_00956;
            }
            goto L_00690;
        }
        if ((((_reg9 < 5) && !(_reg12)) && (pos != undefined))) {
            _root.spawnCrate(pos, SCALE);
        }
    }
    if ((shake >= 0)) {
        _root.game._x = ((gameX + random(shake)) - (shake / 2));
        _root.game._y = ((gameY + random(shake)) - (shake / 2));
        shake = (shake - 0.5);
    }
    if ((aliveCount <= 1)) {
        if ((endCount >= 0)) {
            endCount = (endCount - 1);
        }
        if ((endCount == NUMBEROFFRAMESFROZEN)) {
            _root.game.tank0.turret.stop();
            _root.game.tank1.turret.stop();
            _root.game.tank2.turret.stop();
            frozen = true;
            assignPoints();
            unsentRoundsCompleted = (unsentRoundsCompleted + 1);
            if ((unsentRoundsCompleted >= 10)) {
                uploadGameStatistics();
                unsentKills = new Array();
                unsentVictories = new Array();
                unsentRoundsCompleted = 0;
                unsentScraps = 0;
            }
        }
        if ((endCount == 0)) {
            cleanUpBattle();
            resetCount = NUMBEROFFRAMESBEFORERESET;
        }
    }
    if ((resetCount >= 0)) {
        resetCount = (resetCount - 1);
    }
    if ((resetCount == 0)) {
        endCount = (NUMBEROFFRAMESBEFOREEND + NUMBEROFFRAMESFROZEN);
        frozen = false;
        setupBattle();
    }
};

// --- DoAction #2 ---
function presss() {
    Mouse.show();
    opaqueBackground = 16777214;
}
btn_menu.onRelease = presss;
