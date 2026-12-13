"""Data-only geometry oracle for offline replay reference checks."""
import collections
import json

class BoardOracle:
    def __init__(self,path,allow_multiple_arcs=False):
        board=json.loads(path.read_text(encoding='utf-8'))
        self.nodes={n['id']:n for n in board['nodes']}
        self.ids={(n['x'],n['y']):n['id'] for n in board['nodes']}
        self.allow_multiple_arcs=allow_multiple_arcs
    def point(self,node):
        n=self.nodes[node];return n['x'],n['y']
    def is_node(self,x,y):return (x,y) in self.ids
    def is_camp_node(self,x,y):
        node=self.ids.get((x,y));return node is not None and self.nodes[node]['kind']=='camp'
    def road_neighbors(self,x,y):
        node=self.ids.get((x,y));return [] if node is None else [self.point(n) for n in self.nodes[node]['roads']]
    def rail_path_ok(self,source,target,occupancy,code):
        return self.rail_path(source,target,occupancy,code) is not None
    def rail_path(self,source,target,occupancy,code,allow_multiple_arcs=None):
        if allow_multiple_arcs is None:allow_multiple_arcs=self.allow_multiple_arcs
        if source not in self.ids or target not in self.ids or source==target:return None
        start=self.ids[source];goal=self.ids[target]
        queue=collections.deque((start,e['to'],int(e['arc'] and code!=13),(start,e['to'])) for e in self.nodes[start]['rails']);seen=set()
        while queue:
            previous,current,turns,path=queue.popleft()
            key=(current,current,0) if code==13 else (previous,current,turns)
            if key in seen or current==start:continue
            seen.add(key)
            if current==goal:return [self.point(n) for n in path]
            if self.point(current) in occupancy:continue
            node=self.nodes[current]
            for edge in node['rails']:
                to=edge['to']
                if to==previous:continue
                used=turns
                if code!=13:
                    pair=[previous,to]
                    if pair not in node['rail_through']:continue
                    classifications=node.get('rail_turns')
                    if classifications is None:raise ValueError('unknown rail turn classification')
                    incoming_arc=any(e['to']==previous and e['arc'] for e in node['rails'])
                    used+=int(edge['arc'])+int(pair in classifications and not incoming_arc and not edge['arc'])
                    if allow_multiple_arcs:used=0
                    elif used>1:continue
                queue.append((current,to,used,path+(to,)))
        return None
